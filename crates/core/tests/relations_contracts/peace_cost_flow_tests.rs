//! Formal peace cost pipeline, including conservative unknown conference state.
//! Synthetic multipliers are test inputs, not native formula calibration.
use aoww_core::sim::World;
use aoww_core::sim::{
    Command, CountryId, NONE, PeaceAction, PeaceBid, PeaceCostModifier, PeaceParticipant, PeacePending, PeaceRules, WarMode,
};
use aoww_core::testkit::steps::apply_command;
use aoww_core::testkit::steps::peace_cost_modifier_answer;
#[cfg(test)]
use aoww_core::testkit::steps::record_war_goal_origin;
use aoww_core::testkit::steps::set_faction_rule;
use aoww_sim_politics::peace::peace_state_value;
use std::sync::Arc;

use aoww_core::testkit::strict_script as script;

fn fixture() -> (World, u32) {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL", "FRA", "ITA"], 2, 2);
    fixture_with_data(data)
}

fn fixture_with_data(data: aoww_core::game_data::GameData) -> (World, u32) {
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader.fill(None);
    for rules in &mut w.diplomacy.factions.rules {
        rules.clear();
    }
    w.politics.ideology.fill(aoww_core::country_ai::Ideology::Neutrality);
    let state = w.state_owner.iter().position(|&owner| owner == 1).unwrap() as u32;
    w.war.peace_pending.push(PeacePending {
        defeated: 1,
        defeated_countries: vec![1],
        winner: 0,
        deadline: 30,
        states: vec![state],
        participants: [0, 2]
            .into_iter()
            .map(|country| PeaceParticipant { country, allocation: 10000.0, granted: 10000.0, ..Default::default() })
            .collect(),
        ..Default::default()
    });
    let rules = Arc::make_mut(&mut w.st);
    rules.peace_rules = PeaceRules::default();
    rules.peace_rules.values.insert("STATE_VALUE_BASE".into(), 100.0);
    rules.peace_rules.values.insert("STATE_VALUE_BUILDING_SLOTS_MULT".into(), 0.0);
    rules.peace_rules.values.insert("STATE_VALUE_MANPOWER_FACTOR".into(), 0.0);
    (w, state)
}

fn native_identity_fixture(dir: &std::path::Path) -> (World, u32) {
    let mut data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL", "FRA", "ITA"], 2, 2);
    let path = dir.join("common/country_tags");
    let mut files = std::fs::read_dir(&path)
        .expect("native country-tag directory REQUIRED")
        .map(|entry| entry.expect("native country-tag entry must be readable").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect::<Vec<_>>();
    files.sort();
    assert!(!files.is_empty(), "native country-tag files REQUIRED");
    let mut tags = std::collections::BTreeSet::new();
    for file in files {
        let text = aoww_core::pdx::read_text(&file).expect("native country-tag file must be readable");
        let (tree, warnings) = aoww_core::pdx::parse(&text);
        assert!(warnings.is_empty(), "malformed native country tags {}: {warnings:?}", file.display());
        for item in &tree.items {
            if let (Some(tag), Some(source)) = (item.key, item.value.as_str())
                && tag.len() == 3
                && source.ends_with(".txt")
            {
                tags.insert(tag.to_owned());
            }
        }
    }
    assert!(tags.contains("CHI") && tags.contains("RNG"), "native peace literal identities REQUIRED");
    // Identity only: no native history, ownership or industrial state is
    // invented. The four original countries and all state/province indices
    // stay unchanged; countries without states initialize as dead identities.
    for tag in tags {
        if data.tag_index.contains_key(&tag) {
            continue;
        }
        let index = u16::try_from(data.countries.len()).expect("country identity capacity");
        assert_ne!(index, NONE, "NONE cannot be a country identity");
        data.tag_index.insert(tag.clone(), index);
        data.countries.push(aoww_core::game_data::Country { tag, color: [128; 3], ui_color: None });
        data.history.push(aoww_core::game_data::CountryHistory::default());
    }
    assert_eq!(data.countries.len(), data.history.len());
    let (w, state) = fixture_with_data(data);
    assert_eq!(&w.st.tags[..4], &["GER", "POL", "FRA", "ITA"]);
    for tag in ["CHI", "RNG"] {
        let index = w.st.tag_lookup[tag] as usize;
        assert!(!w.alive[index], "additional native tag is an identity without native historical state");
    }
    (w, state)
}

fn modifier(w: &mut World, id: &str, actions: &[&str], enable: &str, multiplier: f64, faction: bool) {
    Arc::make_mut(&mut w.st).peace_rules.cost_modifiers.insert(
        id.into(),
        PeaceCostModifier {
            actions: actions.iter().map(|action| (*action).into()).collect(),
            category: Some("test".into()),
            faction,
            enable: Some(script(enable)),
            multiplier,
        },
    );
}

fn faction_rule(w: &mut World, id: &str, references: &[&str]) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).faction_rule_defs).rules.insert(
        id.into(),
        aoww_core::faction_rules::FactionRuleDef {
            kind: "peace_conference_rules".into(),
            peace_action_modifiers: references.iter().map(|id| (*id).into()).collect(),
            ..Default::default()
        },
    );
}

fn bytes(w: &World) -> Vec<u8> {
    let mut cloned = w.clone();
    let mut b = aoww_core::save::Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut cloned, &mut b);
    b.written().unwrap()
}

fn restore(template: &World, data: Vec<u8>) -> World {
    let mut loaded = template.clone();
    aoww_core::testkit::decode_world(&mut loaded, data).unwrap();
    loaded
}

#[test]
fn peace_cost_flow_four_scopes_use_state_giver_instead_of_primary_defeated() {
    let (mut w, state) = fixture();
    w.state_owner[state as usize] = aoww_types::CountryId(3);
    w.war.peace_pending[0].defeated_countries.push(3);
    let enable = script("ROOT = { tag = GER } FROM = { tag = FRA } FROM.FROM = { tag = ITA } FROM.FROM.FROM = { is_core_of = POL }");
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 2, PeaceAction::Take, &enable), Some(true));
    assert_eq!(peace_cost_modifier_answer(&w, 1, 2, state, 0, PeaceAction::Take, &enable), Some(false));
    modifier(
        &mut w,
        "scope",
        &["take_states"],
        "ROOT.FROM = { tag = FRA } ROOT.FROM.FROM = { tag = ITA } ROOT.FROM.FROM.FROM = { is_core_of = POL }",
        0.37,
        false,
    );
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 2, PeaceAction::Take), Some(37.0));
}

#[test]
fn peace_cost_flow_action_filter_precedes_unknown_enable_and_arrays_match() {
    let (mut w, state) = fixture();
    modifier(&mut w, "array", &["puppet", "liberate"], "always = yes", 0.6, false);
    modifier(&mut w, "unavailable_action", &["force_government"], "unsupported_peace_probe = yes", 0.01, false);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), Some(100.0));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 1, PeaceAction::Puppet), Some(60.0));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 1, PeaceAction::Liberate), Some(60.0));
    modifier(&mut w, "unknown_puppet", &["puppet"], "unsupported_peace_probe = yes", 0.01, false);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 1, PeaceAction::Puppet), None);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 1, PeaceAction::Liberate), Some(60.0));
}

#[test]
fn peace_cost_flow_singular_take_state_is_not_aliased_to_take_states() {
    let (mut w, state) = fixture();
    modifier(&mut w, "singular", &["take_state"], "unsupported_peace_probe = yes", 0.01, false);
    modifier(&mut w, "canonical", &["take_states"], "always = yes", 0.5, false);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), Some(50.0));
}

#[test]
fn peace_cost_flow_faction_reference_to_non_faction_modifier_rejects_without_mutation() {
    let (mut w, state) = fixture();
    modifier(&mut w, "generic", &["puppet"], "always = yes", 0.5, false);
    faction_rule(&mut w, "invalid_reference", &["generic"]);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.rules[0].push("invalid_reference".into());
    let before = bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), None);
    assert_eq!(bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

#[test]
fn peace_cost_flow_generic_enable_preserves_three_valued_boolean_logic() {
    let (mut w, state) = fixture();
    for (enable, expected) in [
        ("always = yes", Some(true)),
        ("always = no", Some(false)),
        ("unsupported_peace_probe = yes", None),
        ("AND = { unsupported_peace_probe = yes always = no }", Some(false)),
        ("OR = { unsupported_peace_probe = yes always = yes }", Some(true)),
        ("NOT = { unsupported_peace_probe = yes }", None),
    ] {
        assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 0, PeaceAction::Take, &script(enable)), expected, "{enable}");
        modifier(&mut w, "condition", &["take_states"], enable, 0.5, false);
        assert_eq!(
            aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take),
            expected.map(|active| if active { 50.0 } else { 100.0 })
        );
    }
}

#[test]
fn peace_cost_flow_generic_product_ceil_once_contest_and_cost_cap() {
    let (mut w, state) = fixture();
    for core in w.state_grid.state_cores[state as usize].clone() {
        if ![0].contains(&core) {
            aoww_core::testkit::diplomacy::set_state_core(&mut w, state as usize, CountryId(core), false);
        }
    }
    aoww_core::testkit::diplomacy::set_state_core(&mut w, state as usize, CountryId(0), true);
    w.state_grid.state_claims[state as usize] = vec![0];
    let capital = w.st.states[state as usize].capital as usize;
    w.controller[capital] = aoww_types::CountryId(0);
    w.occupation.state_compliance[state as usize] = 50;
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    modifier(&mut w, "core", &["take_states"], "FROM.FROM.FROM = { is_core_of = ROOT.FROM }", 0.25, false);
    modifier(&mut w, "claim", &["take_states"], "FROM.FROM.FROM = { is_claimed_by = ROOT.FROM }", 0.9, false);
    modifier(
        &mut w,
        "occupation",
        &["take_states", "puppet", "liberate"],
        "FROM.FROM.FROM = { is_controlled_by = ROOT compliance > 0 }",
        0.8,
        false,
    );
    modifier(&mut w, "ideology", &["take_states"], "ROOT = { has_government = fascism }", 0.9, false);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), Some((100.0f64 * 0.25 * 0.9 * 0.8 * 0.9).ceil()));
    w.war.peace_pending[0].bids.push(PeaceBid { bidder: 2, state, recipient: 2, contests: 2, ..Default::default() });
    assert_eq!(
        aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take),
        Some((100.0f64 * 0.25 * 0.9 * 0.8 * 0.9 * 1.2f64.powi(2)).ceil())
    );
    Arc::make_mut(&mut w.st).peace_rules.values.insert("PEACE_ACTION_MAX_COST".into(), 10.0);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), Some(10.0));
}

#[test]
fn peace_cost_flow_faction_selected_references_bypass_enable_and_do_not_follow_recipient() {
    let (mut w, state) = fixture();
    modifier(&mut w, "faction_discount", &["take_states"], "unsupported_peace_probe = yes", 0.4, true);
    modifier(&mut w, "faction_extra", &["take_states"], "always = no", 1.1, true);
    faction_rule(&mut w, "discount", &["faction_discount"]);
    faction_rule(&mut w, "discount_alias", &["faction_discount"]);
    faction_rule(&mut w, "extra", &["faction_extra"]);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(2);
    assert!(set_faction_rule(&mut w, CountryId(2), "discount"));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 2, PeaceAction::Take), Some(100.0));
    assert!(set_faction_rule(&mut w, CountryId(0), "discount"));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 2, PeaceAction::Take), Some(40.0));
    assert!(set_faction_rule(&mut w, CountryId(0), "discount_alias"));
    assert_eq!(
        aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 2, PeaceAction::Take),
        Some(40.0),
        "the same source referenced by two rules multiplies once"
    );
    assert!(set_faction_rule(&mut w, CountryId(0), "extra"));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 2, PeaceAction::Take), Some((100.0f64 * 0.4 * 1.1).ceil()));
    let once = aoww_core::sim::world_day::checksum(&w);
    assert!(set_faction_rule(&mut w, CountryId(0), "extra"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), once);
    faction_rule(&mut w, "missing_reference", &["unresolved_modifier"]);
    assert!(set_faction_rule(&mut w, CountryId(0), "missing_reference"));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), None);
}

#[test]
fn peace_cost_flow_pc_queries_distinguish_live_settled_and_unsettled_dispositions() {
    let (mut w, state) = fixture();
    let puppet = script("FROM = { pc_is_puppeted = yes pc_is_puppeted_by = ROOT }");
    let liberated = script("FROM = { pc_is_liberated = yes }");
    w.diplomacy.subjects.overlord[1] = Some(0);
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 1, PeaceAction::Puppet, &puppet), Some(true));
    w.diplomacy.subjects.overlord[1] = None;
    w.war.peace_pending[0].bids.push(PeaceBid {
        bidder: 0,
        state,
        recipient: 1,
        action: PeaceAction::Puppet,
        cost: 100.0,
        ..Default::default()
    });
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 1, PeaceAction::Puppet, &puppet), None);
    w.war.peace_pending[0].bids[0].settled = true;
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 1, PeaceAction::Puppet, &puppet), Some(true));
    w.war.peace_pending[0].bids[0].action = PeaceAction::Liberate;
    w.war.peace_pending[0].bids[0].settled = false;
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 1, PeaceAction::Liberate, &liberated), None);
    w.war.peace_pending[0].bids[0].settled = true;
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 1, PeaceAction::Liberate, &liberated), Some(true));
    for unknown in ["FROM = { pc_is_forced_government = yes }", "pc_current_score > 0"] {
        assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 1, PeaceAction::Liberate, &script(unknown)), None);
    }
    w.wars.declare(0, 1);
    w.wars.declare(2, 1);
    let shared_war = script("ROOT = { has_war_together_with = FROM }");
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 2, PeaceAction::Take, &shared_war), Some(true));
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 1, PeaceAction::Take, &shared_war), Some(false));
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[3] = Some(0);
    w.wars.declare(3, 1);
    assert_eq!(
        peace_cost_modifier_answer(&w, 1, 0, state, 3, PeaceAction::Take, &shared_war),
        None,
        "same faction plus common enemy does not establish conference-side or war identity"
    );
}

#[test]
fn peace_cost_flow_unknown_rejects_direct_and_batch_commands_before_any_reservation() {
    // The preflight succeeds, but the first queued bid changes a conference
    // predicate used by the second quote. Exercise the real batch consumer's
    // rollback rather than only its initial immutable validator.
    let (mut dynamic, first) = fixture();
    let next = dynamic.state_owner.iter().enumerate().find(|(s, owner)| **owner == 1 && *s != first as usize).unwrap().0 as u32;
    dynamic.war.peace_pending[0].states.push(next);
    let first_id = dynamic.st.states[first as usize].id;
    modifier(&mut dynamic, "dynamic_claim", &["take_states"], &format!("{first_id} = {{ pc_is_state_claimed = no }}"), 0.5, false);
    assert_eq!(aoww_core::sim::peace::peace_cost(&dynamic, 1, 0, first, 0, PeaceAction::Take), Some(50.0));
    assert_eq!(aoww_core::sim::peace::peace_cost(&dynamic, 1, 0, next, 0, PeaceAction::Take), Some(50.0));
    let batch = Command::Peace(aoww_core::sim::PeaceCommand::PeaceTake { owner: CountryId(0), defeated: 1, states: vec![first, next] });
    assert!(aoww_core::sim::peace::peace_validate_command(&dynamic, &batch).is_ok());
    let mut witness = dynamic.clone();
    aoww_core::sim::peace::peace_demand(&mut witness, 1, 0, first, 0, PeaceAction::Take).unwrap();
    assert_eq!(witness.war.peace_pending[0].bids.len(), 1);
    assert!(!witness.war.peace_pending[0].bids[0].settled);
    assert_eq!(aoww_core::sim::peace::peace_cost(&witness, 1, 0, next, 0, PeaceAction::Take), None);
    let dynamic_before = bytes(&dynamic);
    let dynamic_checksum = aoww_core::sim::world_day::checksum(&dynamic);
    assert!(apply_command(&mut dynamic, &batch).is_err());
    assert_eq!(bytes(&dynamic), dynamic_before, "later Unknown must undo the first queued bid and its score reservation");
    assert_eq!(aoww_core::sim::world_day::checksum(&dynamic), dynamic_checksum);

    let (mut w, state) = fixture();
    let second = w.state_owner.iter().enumerate().find(|(s, owner)| **owner == 1 && *s != state as usize).unwrap().0 as u32;
    w.war.peace_pending[0].states.push(second);
    for core in w.state_grid.state_cores[second as usize].clone() {
        if ![0, 1].contains(&core) {
            aoww_core::testkit::diplomacy::set_state_core(&mut w, second as usize, CountryId(core), false);
        }
    }
    for core in [0, 1] {
        aoww_core::testkit::diplomacy::set_state_core(&mut w, second as usize, CountryId(core), true);
    }
    modifier(
        &mut w,
        "unknown",
        &["take_states"],
        "OR = { FROM.FROM.FROM = { is_core_of = GER } unsupported_peace_probe = yes }",
        0.01,
        false,
    );
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, second, 0, PeaceAction::Take), Some(1.0));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), None);
    let before = bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::peace::peace_demand(&mut w, 1, 0, state, 0, PeaceAction::Take).is_err());
    assert!(
        aoww_core::sim::peace::peace_validate_command(
            &w,
            &Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
                owner: CountryId(0),
                defeated: 1,
                state,
                recipient: 0,
                action: PeaceAction::Take
            })
        )
        .is_err()
    );
    assert!(
        aoww_core::sim::peace::peace_validate_command(
            &w,
            &Command::Peace(aoww_core::sim::PeaceCommand::PeaceTake { owner: CountryId(0), defeated: 1, states: vec![second, state] })
        )
        .is_err()
    );
    assert_eq!(bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    // Make every state unknown before allowing the actual AI demand loop.
    for core in w.state_grid.state_cores[second as usize].clone() {
        if ![1].contains(&core) {
            aoww_core::testkit::diplomacy::set_state_core(&mut w, second as usize, CountryId(core), false);
        }
    }
    aoww_core::testkit::diplomacy::set_state_core(&mut w, second as usize, CountryId(1), true);
    w.session.human_country = Some(0);
    aoww_core::testkit::steps::tick_peace_conferences(&mut w);
    assert!(w.war.peace_pending[0].bids.is_empty());
    assert!(w.war.peace_pending[0].participants.iter().all(|participant| participant.spent == 0.0));
    for value in [f64::NAN, f64::INFINITY, -1.0, 0.0] {
        modifier(&mut w, "unknown", &["take_states"], "always = yes", value, false);
        assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), None);
    }
}

#[test]
fn peace_cost_flow_context_restores_after_unknown_and_full_save_continues_single_reservation() {
    let (mut w, state) = fixture();
    w.event_queue.script_from = 2;
    w.script_vars.country_vars[0].insert("copy".into(), 3.0);
    w.script_vars.country_vars[0].insert("balance".into(), 3.0);
    w.script_vars.country_arrays[0].insert("test_states".into(), vec![w.st.states[state as usize].id.to_string()]);
    assert_eq!(
        peace_cost_modifier_answer(&w, 1, 0, state, 0, PeaceAction::Take, &script("check_variable = { balance = ROOT.copy }")),
        Some(true)
    );
    assert_eq!(
        peace_cost_modifier_answer(
            &w,
            1,
            0,
            state,
            0,
            PeaceAction::Take,
            &script("FROM.FROM.FROM = { is_in_array = { array = GER.test_states value = THIS } }")
        ),
        Some(true),
        "state THIS is the external state ID, not a country owner or internal state index"
    );
    modifier(&mut w, "known", &["take_states"], "ROOT = { tag = GER } FROM = { tag = GER }", 0.5, false);
    let before = bytes(&w);
    assert_eq!(peace_cost_modifier_answer(&w, 1, 0, state, 0, PeaceAction::Take, &script("unsupported_peace_probe = yes")), None);
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), Some(50.0));
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 2, state, 2, PeaceAction::Take), Some(100.0));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("ROOT = { tag = FRA }"), 2), Some(true));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("FROM = { tag = FRA }"), 0),
        Some(true),
        "peace TLS must restore the ordinary country FROM binding"
    );
    assert_eq!(bytes(&w), before, "quote and failed context evaluation are read-only");
    aoww_core::sim::peace::peace_demand(&mut w, 1, 0, state, 0, PeaceAction::Take).unwrap();
    let stored = bytes(&w);
    let mut loaded = restore(&w, stored.clone());
    assert_eq!(bytes(&loaded), stored);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    aoww_core::sim::peace::peace_demand(&mut loaded, 1, 0, state, 0, PeaceAction::Take).unwrap();
    assert_eq!(loaded.war.peace_pending[0].participants[0].spent, 50.0);
    assert_eq!(loaded.war.peace_pending[0].bids.len(), 1);
    assert_eq!(loaded.state_owner[state as usize], 1, "queued demand has not moved a state");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native peace and faction catalogs")]
fn native_peace_cost_flow_generic_and_selected_faction_sources_reach_actual_reservation_and_save() {
    let dir = aoww_core::testkit::game_dir().expect("native game-data REQUIRED");
    let mut rules = PeaceRules::load(&dir).expect("native peace catalog must load");
    let complete_modifiers = rules.cost_modifiers.clone();
    let factions = aoww_core::faction_rules::load(&dir).expect("native faction catalog must load");
    // A bounded native slice: preserve these complete definitions unchanged,
    // without requiring unrelated country-specific scopes in the small World.
    let ids = [
        "generic_is_core",
        "generic_is_core_of_puppet",
        "generic_is_not_losers_core",
        "generic_has_claim",
        "generic_occupies_state",
        "fascism_take_state",
        "faction_rule_modifier_encourage_take_states",
    ];
    for id in ids {
        assert!(rules.cost_modifiers.contains_key(id), "missing native {id}");
    }
    assert_eq!(rules.cost_modifiers["generic_is_core"].multiplier, 0.25);
    assert_eq!(rules.cost_modifiers["faction_rule_modifier_encourage_take_states"].multiplier, 0.9);
    assert_eq!(factions.rules["faction_peace_rule_conquest_focus"].peace_action_modifiers, ["faction_rule_modifier_encourage_take_states"]);
    rules.cost_modifiers.retain(|id, _| ids.contains(&id.as_str()));
    let (mut w, state) = native_identity_fixture(&dir);
    Arc::make_mut(&mut w.st).peace_rules = rules;
    Arc::make_mut(&mut w.st).faction_rule_defs = Arc::new(factions);
    for core in w.state_grid.state_cores[state as usize].clone() {
        if ![0, 1].contains(&core) {
            aoww_core::testkit::diplomacy::set_state_core(&mut w, state as usize, CountryId(core), false);
        }
    }
    for core in [0, 1] {
        aoww_core::testkit::diplomacy::set_state_core(&mut w, state as usize, CountryId(core), true);
    }
    w.state_grid.state_claims[state as usize] = vec![0];
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    let capital = w.st.states[state as usize].capital as usize;
    w.controller[capital] = aoww_types::CountryId(0);
    w.occupation.state_compliance[state as usize] = 10;
    w.diplomacy.factions.leader[0] = Some(0);
    assert!(set_faction_rule(&mut w, CountryId(0), "faction_peace_rule_conquest_focus"));
    let expected = (peace_state_value(&w, state as usize) * 0.25 * 0.9 * 0.8 * 0.9 * 0.9).ceil();
    assert_eq!(aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take), Some(expected));
    // Now require the entire native catalog at the same formal consumer.
    // A recorded non-independence declaration resolves the giver->bidder
    // crushed-independence condition; absence of provenance is not false.
    Arc::make_mut(&mut w.st).peace_rules.cost_modifiers = complete_modifiers;
    w.wars.declare(1, 0);
    record_war_goal_origin(&mut w, CountryId(1), 0, vec!["annex_everything".into()], false).unwrap();
    assert_eq!(
        aoww_core::sim::peace::peace_cost(&w, 1, 0, state, 0, PeaceAction::Take),
        Some(expected),
        "complete native catalog: recipient and giver cores, owned by giver, no third-country core, no special flags/foci, explicit non-independence origin"
    );
    aoww_core::sim::peace::peace_demand(&mut w, 1, 0, state, 0, PeaceAction::Take).unwrap();
    assert_eq!(w.war.peace_pending[0].participants[0].spent, expected);
    let mut loaded = restore(&w, bytes(&w));
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    aoww_core::sim::peace::peace_demand(&mut loaded, 1, 0, state, 0, PeaceAction::Take).unwrap();
    assert_eq!(loaded.war.peace_pending[0].participants[0].spent, expected);
    assert_eq!(loaded.war.peace_pending[0].bids.len(), 1);
}
