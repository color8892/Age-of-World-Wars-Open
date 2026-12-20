//! Operative lifecycle behavior, native rules and save invariants.
use aoww_core::intelligence::OperationDef;
use aoww_core::intelligence::OperativeTraitDef;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::save::Saveable;
use aoww_core::sim::Agency;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Operative;
use aoww_core::sim::RunningOperation;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::operative_lifecycle::CandidateId;
use aoww_core::sim::operative_lifecycle::OperativeDeath;
use aoww_core::sim::operative_lifecycle::OperativeId;
use aoww_core::sim::operative_lifecycle::OperativeLifecycle;
use aoww_core::sim::operative_lifecycle::OperativeProgress;
use aoww_core::sim::operative_lifecycle::operative_lifecycle_valid;
use aoww_core::sim::operative_lifecycle::remove_operative_progress;
use aoww_core::sim::operative_lifecycle::state_operative_lifecycle;
use aoww_core::sim::operative_recruitment::operative_modifier;
use aoww_core::sim::operative_recruitment::recruit_candidate;
use aoww_core::testkit::scenarios::accrue_operative_experience;
use aoww_core::testkit::scenarios::complete_operative_experience;
use aoww_core::testkit::scenarios::generated_operative_traits;
use aoww_core::testkit::scenarios::operative_operation_completed;
use aoww_core::testkit::scenarios::operative_trait_condition;
use aoww_core::testkit::scenarios::tick_operative_candidates;
use aoww_core::testkit::scenarios::tick_operative_captivity;
use aoww_core::testkit::steps::remove_operative;
use aoww_core::testkit::steps::tick_operative_mission_experience;
use std::sync::Arc;

use aoww_core::testkit::script;
fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.people.agency[0] = Some(Agency { created: true, ..Default::default() });
    let tag = w.st.tags[0].clone();
    Arc::make_mut(&mut w.people.character_data)
        .names
        .insert(tag, (vec!["Alice".into(), "Robert".into()], vec!["Smith".into(), "Jones".into()]));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).operative_recruitment_days = 3;
    w
}
fn add_live(w: &mut World, slot: u8, captured: Option<u16>, days_left: u16) {
    w.people.agency[0].as_mut().unwrap().operatives.push(Operative {
        slot,
        captured,
        days_left,
        ready: captured.is_none(),
        identity: None,
    });
}
fn add_trait(w: &mut World, id: &str, cost_milli: u64, conditions: &str, modifiers: &[(&str, f32)]) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operative_traits.insert(
        id.into(),
        OperativeTraitDef {
            trait_type: "basic_trait".into(),
            cost_milli: Some(cost_milli),
            gain_xp_leader: Some(script(conditions)),
            modifiers: modifiers.iter().map(|(k, v)| ((*k).into(), *v)).collect(),
            ..Default::default()
        },
    );
}
fn add_operation(w: &mut World, id: &str, rescue: bool) -> u16 {
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    let index = intel.operations.len() as u16;
    intel.operations.push(OperationDef {
        id: id.into(),
        prevents_captive_death: rescue,
        risk_chance: 0.4,
        extra_chance: 0.2,
        operatives: 1,
        days: 1,
        ..Default::default()
    });
    index
}
fn serialized_lifecycle(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_operative_lifecycle(w, &mut b);
    b.written().map_err(String::from)
}

#[test]
fn operative_lifecycle_vacancy_waits_then_delivers_without_second_training_delay() {
    let mut w = fixture();
    for _ in 0..2 {
        tick_operative_candidates(&mut w, CountryId(0));
    }
    assert_eq!(w.intel.recruitment.pool().candidate_count(0), 0);
    assert_eq!(w.intel.operative_lifecycle.refresh[0].days_left, 1);
    tick_operative_candidates(&mut w, CountryId(0));
    let candidate = w.intel.recruitment.pool().list_candidates(0)[0].id.0;
    assert!(aoww_core::sim::operative_lifecycle::generated_operative_candidate(&w, CountryId(0), candidate));
    assert_eq!(recruit_candidate(&mut w, CountryId(0), candidate), Ok(()));
    let live = &w.people.agency[0].as_ref().unwrap().operatives[0];
    assert!(live.ready && live.identity.is_some());
    assert_eq!(w.intel.recruitment.in_flight_count(0), 0);
    assert!(w.intel.operative_lifecycle.generated.is_empty());
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_nationalities(&w, CountryId(0), 0), [w.st.tags[0].clone()]);
    for _ in 0..5 {
        tick_operative_candidates(&mut w, CountryId(0));
    }
    assert_eq!(w.intel.recruitment.pool().candidate_count(0), 0, "occupied slots cannot generate spare identities every day");
    remove_operative(&mut w, CountryId(0), 0);
    tick_operative_candidates(&mut w, CountryId(0));
    assert_eq!(w.intel.operative_lifecycle.refresh[0].days_left, 2, "new vacancy starts a fresh wait");
}

#[test]
fn operative_lifecycle_filled_vacancy_cancels_refresh_and_existing_candidates_cover_it() {
    let mut w = fixture();
    tick_operative_candidates(&mut w, CountryId(0));
    add_live(&mut w, 0, None, 0);
    tick_operative_candidates(&mut w, CountryId(0));
    assert!(w.intel.operative_lifecycle.refresh.is_empty());
    remove_operative(&mut w, CountryId(0), 0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = History bypass_recruitment = no }"),
        0,
    );
    for _ in 0..10 {
        tick_operative_candidates(&mut w, CountryId(0));
    }
    assert_eq!(w.intel.recruitment.pool().candidate_count(0), 1);
    assert!(w.intel.operative_lifecycle.generated.is_empty());
}

#[test]
fn operative_lifecycle_generated_hire_does_not_advance_another_recruit() {
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = History bypass_recruitment = no }"),
        0,
    );
    let history = w.intel.recruitment.pool().list_candidates(0)[0].id.0;
    recruit_candidate(&mut w, CountryId(0), history).unwrap();
    // The scripted immediate operative occupies the next slot, while a third
    // slot allows the mature candidate to be recruited in this synthetic agency.
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.upgrades.push(aoww_core::intelligence::UpgradeDef { new_operative_slots: vec![2], ..Default::default() });
    w.people.agency[0].as_mut().unwrap().upgrades.push((0, 1));
    for _ in 0..3 {
        tick_operative_candidates(&mut w, CountryId(0));
    }
    let fresh = w.intel.operative_lifecycle.generated[0].candidate;
    let before = w.intel.recruitment.get_in_flight(0, CandidateId(history)).unwrap().days_left;
    recruit_candidate(&mut w, CountryId(0), fresh).unwrap();
    assert_eq!(w.intel.recruitment.get_in_flight(0, CandidateId(history)).unwrap().days_left, before);
    assert!(w.people.agency[0].as_ref().unwrap().operatives.iter().any(|o| o.ready));
}

#[test]
fn operative_lifecycle_captive_dies_at_deadline_and_detaches_assignments() {
    let mut w = fixture();
    w.day = 12;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Archive bypass_recruitment = yes }"),
        0,
    );
    let identity = w.people.agency[0].as_ref().unwrap().operatives[0].identity;
    let live = &mut w.people.agency[0].as_mut().unwrap().operatives[0];
    live.captured = Some(1);
    live.ready = false;
    live.days_left = 2;
    w.people.agency[0].as_mut().unwrap().operations.push(RunningOperation { def: u16::MAX, target: 1, days_left: 0, operatives: vec![0] });
    tick_operative_captivity(&mut w, CountryId(0));
    assert_eq!(w.people.agency[0].as_ref().unwrap().operatives[0].days_left, 1);
    tick_operative_captivity(&mut w, CountryId(0));
    assert!(w.people.agency[0].as_ref().unwrap().operatives.is_empty());
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert!(w.intel.operative_lifecycle.progress.is_empty());
    assert_eq!(w.intel.operative_lifecycle.deaths, [OperativeDeath { owner: 0, slot: 0, identity, captor: 1, day: 12, cause: 0 }]);
    assert!(w.intel.recruitment.get_delivered(0, OperativeId(identity.unwrap())).is_some(), "immutable identity archive survives death");
}

#[test]
fn operative_lifecycle_rescue_protects_death_clock_and_cancellation_restores_it() {
    let mut w = fixture();
    add_live(&mut w, 0, Some(1), 1);
    add_live(&mut w, 1, None, 0);
    let rescue = add_operation(&mut w, "operation_rescue_operative", true);
    w.people.agency[0].as_mut().unwrap().operations.push(RunningOperation { def: rescue, target: 1, days_left: 35, operatives: vec![1] });
    for _ in 0..10 {
        tick_operative_captivity(&mut w, CountryId(0));
    }
    assert_eq!(w.people.agency[0].as_ref().unwrap().operatives[0].days_left, 1);
    w.people.agency[0].as_mut().unwrap().operations.clear();
    tick_operative_captivity(&mut w, CountryId(0));
    assert!(!w.people.agency[0].as_ref().unwrap().operatives.iter().any(|o| o.slot == 0));
    assert_eq!(w.intel.operative_lifecycle.deaths.len(), 1);
}

#[test]
fn operative_lifecycle_dead_captor_releases_instead_of_executing() {
    let mut w = fixture();
    add_live(&mut w, 0, Some(1), 1);
    w.alive[1] = false;
    tick_operative_captivity(&mut w, CountryId(0));
    let live = &w.people.agency[0].as_ref().unwrap().operatives[0];
    assert!(live.ready && live.captured.is_none() && live.days_left == 0);
    assert!(w.intel.operative_lifecycle.deaths.is_empty());
}

#[test]
fn operative_lifecycle_suicide_pills_roll_once_even_when_rescue_freezes_clock() {
    let mut w = fixture();
    let days = w.st.defines.operative_capture_days;
    add_live(&mut w, 0, Some(1), days);
    add_live(&mut w, 1, None, 0);
    let rescue = add_operation(&mut w, "operation_rescue_operative", true);
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.upgrades.push(aoww_core::intelligence::UpgradeDef {
        level_modifiers: vec![[("operative_death_on_capture_chance".into(), 1.0)].into()],
        ..Default::default()
    });
    w.people.agency[0].as_mut().unwrap().operations.push(RunningOperation { def: rescue, target: 1, days_left: 35, operatives: vec![1] });
    // First capture processing happened before pills were acquired.
    tick_operative_captivity(&mut w, CountryId(0));
    assert!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().capture_checked.is_some());
    w.people.agency[0].as_mut().unwrap().upgrades.push((0, 1));
    tick_operative_captivity(&mut w, CountryId(0));
    assert_eq!(w.people.agency[0].as_ref().unwrap().operatives.len(), 2, "new upgrade cannot reroll an old capture");
    remove_operative_progress(&mut w, CountryId(0), 0);
    tick_operative_captivity(&mut w, CountryId(0));
    assert!(!w.people.agency[0].as_ref().unwrap().operatives.iter().any(|o| o.slot == 0));
    assert_eq!(w.intel.operative_lifecycle.deaths[0].cause, 1);
}

#[test]
fn operative_lifecycle_network_xp_requires_a_ready_assigned_person_and_matching_conditions() {
    let mut w = fixture();
    add_live(&mut w, 0, None, 0);
    add_trait(&mut w, "network_trait", 2000, "operative_leader_mission = build_intel_network", &[]);
    add_trait(&mut w, "wrong_operation", 2000, "operative_leader_operation = operation_capture_cipher", &[]);
    add_trait(&mut w, "unknown_condition", 2000, "unhandled_operative_rule = yes", &[]);
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap() as u16;
    let capital = w.st.states[state as usize].capital as usize;
    Arc::make_mut(&mut w.st).vp[capital] = 15;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(0),
            target: 1,
            state,
            operatives: vec![0],
        })],
    );
    tick_operative_mission_experience(&mut w, CountryId(0));
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().xp_milli, 1000);
    assert!(!aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0).contains(&"network_trait".into()));
    w.people.agency[0].as_mut().unwrap().operatives[0].ready = false;
    tick_operative_mission_experience(&mut w, CountryId(0));
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().xp_milli, 1000);
    w.people.agency[0].as_mut().unwrap().operatives[0].ready = true;
    tick_operative_mission_experience(&mut w, CountryId(0));
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0), ["network_trait"]);
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().trait_xp.len(), 1);
}

#[test]
fn operative_lifecycle_completed_operation_awards_traits_and_consumes_their_probability_modifiers() {
    let mut w = fixture();
    add_live(&mut w, 0, None, 0);
    let def = add_operation(&mut w, "operation_infiltrate_civilian", false);
    add_trait(
        &mut w,
        "operative_infiltrator",
        18_000,
        "OR = { operative_leader_operation = operation_infiltrate_civilian operative_leader_operation = operation_rescue_operative }",
        &[("operation_infiltrate_risk", -0.25), ("operation_infiltrate_outcome", 0.25)],
    );
    let op = RunningOperation { def, target: 1, days_left: 0, operatives: vec![0] };
    complete_operative_experience(&mut w, CountryId(0), &op);
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0), ["operative_infiltrator"]);
    let (risk, outcome) = aoww_core::sim::operative_recruitment::operative_operation_chances(
        &w,
        CountryId(0),
        &op,
        &w.st.intel_data.operations[def as usize],
    );
    assert!((risk - 0.3).abs() < 1e-6 && (outcome - 0.25).abs() < 1e-6);
    remove_operative(&mut w, CountryId(0), 0);
    add_live(&mut w, 0, None, 0);
    assert!(
        aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0).is_empty(),
        "reusing a slot cannot inherit another person's earned traits"
    );
}

#[test]
fn operative_lifecycle_rescue_and_linguist_script_rewards_preserve_the_identity_archive() {
    let mut w = fixture();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Agent traits = { operative_linguist } bypass_recruitment = yes }"),
        0,
    );
    let identity = w.people.agency[0].as_ref().unwrap().operatives[0].identity.unwrap();
    let rescue = add_operation(&mut w, "operation_rescue_operative", true);
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.operative_traits.insert("operative_escape_artist".into(), Default::default());
    intel.operative_traits.insert("operative_linguist".into(), Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert("on_operation_completed".into(),aoww_core::on_actions::OnActionDef {
        effects:vec![script("every_operative = { if = { limit = { NOT = { has_trait = operative_escape_artist } } add_unit_leader_trait = operative_escape_artist }
            if = { limit = { has_trait = operative_linguist NOT = { has_nationality = FROM } } add_nationality = FROM } }")],events:Vec::new(), state_events: Vec::new(), leader_events: Vec::new(), random_events: Vec::new()});
    let op = RunningOperation { def: rescue, target: 1, days_left: 0, operatives: vec![0] };
    complete_operative_experience(&mut w, CountryId(0), &op);
    operative_operation_completed(&mut w, CountryId(0), &op, None);
    assert_eq!(
        aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0),
        ["operative_escape_artist", "operative_linguist"]
    );
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_nationalities(&w, CountryId(0), 0), [w.st.tags[1].clone()]);
    assert_eq!(w.intel.recruitment.get_delivered(0, OperativeId(identity)).unwrap().spec.traits.as_ref().unwrap(), &["operative_linguist"]);
    complete_operative_experience(&mut w, CountryId(0), &op);
    operative_operation_completed(&mut w, CountryId(0), &op, None);
    assert_eq!(
        aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().earned_traits,
        ["operative_escape_artist"]
    );
    assert!(operative_lifecycle_valid(&w));
}

#[test]
fn operative_lifecycle_foreign_nationality_condition_and_unknown_branch_are_conservative() {
    let mut w = fixture();
    let foreign = w.st.tags[1].clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("create_operative_leader = {{ name = Linguist nationalities = {{ {foreign} }} bypass_recruitment = yes }}")),
        0,
    );
    add_trait(&mut w, "linguist", 1000, "NOT = { operative_leader_mission = no_mission } NOT = { has_nationality = FROM }", &[]);
    accrue_operative_experience(&mut w, CountryId(0), 0, 1, "build_intel_network", None, 1000);
    assert!(aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0).is_empty());
    assert_eq!(
        operative_trait_condition(
            &w,
            &script("OR = { unknown = yes operative_leader_mission = build_intel_network }"),
            CountryId(0),
            1,
            "build_intel_network",
            None,
            &[],
            false
        ),
        Some(true)
    );
    assert_eq!(
        operative_trait_condition(
            &w,
            &script("OR = { unknown = yes operative_leader_mission = no_mission }"),
            CountryId(0),
            1,
            "build_intel_network",
            None,
            &[],
            false
        ),
        None
    );
}

#[test]
fn operative_lifecycle_weight_zero_and_unknown_scripts_never_generate_a_trait() {
    let mut w = fixture();
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.lifecycle_rules.personality_chances = vec![1.0, 1.0];
    intel.lifecycle_rules.basic_chances.clear();
    intel.operative_traits.insert("allowed".into(), OperativeTraitDef { trait_type: "personality_trait".into(), ..Default::default() });
    intel.operative_traits.insert(
        "event_only".into(),
        OperativeTraitDef {
            trait_type: "personality_trait".into(),
            new_commander_weight: Some(script("factor = 0")),
            ..Default::default()
        },
    );
    intel.operative_traits.insert(
        "unknown".into(),
        OperativeTraitDef {
            trait_type: "personality_trait".into(),
            new_commander_weight: Some(script("unsupported_weight = 5")),
            ..Default::default()
        },
    );
    for day in 0..20 {
        w.day = day;
        assert_eq!(generated_operative_traits(&w, CountryId(0), day), ["allowed"]);
    }
}

#[test]
fn operative_lifecycle_state_round_trips_rejects_downgrade_and_invalid_identity() {
    let mut w = fixture();
    add_live(&mut w, 0, None, 0);
    add_trait(&mut w, "network_trait", 2000, "operative_leader_mission = build_intel_network", &[]);
    accrue_operative_experience(&mut w, CountryId(0), 0, 1, "build_intel_network", None, 1000);
    let bytes = serialized_lifecycle(&mut w).unwrap();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    let saved = w.intel.operative_lifecycle.clone();
    w.intel.operative_lifecycle = Default::default();
    state_operative_lifecycle(&mut w, &mut b);
    assert!(b.done().is_ok());
    assert_eq!(w.intel.operative_lifecycle, saved);
    w.intel.operative_lifecycle.progress[0].identity = Some(u64::MAX);
    assert!(serialized_lifecycle(&mut w).is_err());
}

#[test]
fn operative_lifecycle_reader_rejects_forged_captive_and_trait_references() {
    let mut w = fixture();
    add_live(&mut w, 0, None, 0);
    let mut forged = OperativeLifecycle {
        progress: vec![OperativeProgress {
            owner: 0,
            slot: 0,
            identity: None,
            earned_traits: vec!["unknown".into()],
            capture_checked: Some(u16::MAX),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    forged.state(&mut b);
    let mut b = Bin::reader(b.written().unwrap());
    b.header(&mut Header::default());
    state_operative_lifecycle(&mut w, &mut b);
    assert!(b.done().unwrap_err().to_string().contains("invalid operative lifecycle"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary operative traits and defines")]
fn operative_lifecycle_real_data_costs_conditions_rescue_and_all_earned_traits() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let intel = aoww_core::intelligence::load(&dir).unwrap();
    assert_eq!(intel.lifecycle_rules.max_recruited, 10);
    assert_eq!(intel.lifecycle_rules.network_daily_xp_milli, 1000);
    assert_eq!(intel.lifecycle_rules.operation_completion_xp_milli, 18_000);
    assert_eq!(intel.lifecycle_rules.personality_chances, [0.5, 0.1]);
    assert_eq!(intel.lifecycle_rules.basic_chances, [0.25, 0.05]);
    assert!(intel.lifecycle_rules.status_chances.is_empty());
    assert_eq!(intel.lifecycle_rules.rescue_escape_chance, 0.15);
    assert_eq!(intel.lifecycle_rules.linguist_nationality_chance, 0.2);
    let native_traits = [
        "operative_commando",
        "operative_seducer",
        "operative_infiltrator",
        "operative_master_interrogator",
        "operative_linguist",
        "operative_double_agent",
        "operative_tough",
        "operative_safe_cracker",
        "operative_well_groomed",
        "operative_natural_orator",
        "operative_escape_artist",
        "operative_demolition_expert",
    ];
    assert_eq!(intel.operative_traits.len(), native_traits.len());
    for id in native_traits {
        let def = &intel.operative_traits[id];
        assert!(def.unsupported.is_empty(), "unsupported native operative modifier in {id}: {:?}", def.unsupported);
    }
    // These traits carry identity/hook semantics rather than invented numeric buffs.
    assert!(intel.operative_traits["operative_linguist"].modifiers.is_empty());
    assert!(intel.operative_traits["operative_double_agent"].modifiers.is_empty());
    assert!(intel.operation("operation_rescue_operative").unwrap().prevents_captive_death);
    assert_eq!(intel.operative_traits["operative_commando"].cost_milli, Some(600_000));
    let mut w = fixture();
    Arc::make_mut(&mut w.st).intel_data = Arc::new(intel);
    add_live(&mut w, 0, None, 0);
    let upgrade = w.st.intel_data.upgrades.iter().position(|u| u.id == "upgrade_commando_training").unwrap();
    let mut trained = w.clone();
    assert_eq!(aoww_core::sim::operative_recruitment::operative_skill_level(&trained, CountryId(0), 0), Some(1));
    accrue_operative_experience(&mut trained, CountryId(0), 0, 1, "build_intel_network", None, 999_999);
    assert_eq!(aoww_core::sim::operative_recruitment::operative_skill_level(&trained, CountryId(0), 0), Some(1));
    accrue_operative_experience(&mut trained, CountryId(0), 0, 1, "build_intel_network", None, 1);
    assert_eq!(aoww_core::sim::operative_recruitment::operative_skill_level(&trained, CountryId(0), 0), Some(2));
    assert_eq!(operative_modifier(&trained, CountryId(0), 0, "intel_network_gain"), 0.25);
    assert_eq!(operative_modifier(&trained, CountryId(0), 0, "intelligence_agency_defense"), 0.25);
    let operation = RunningOperation { target: 1, operatives: vec![0], ..Default::default() };
    let def = OperationDef { id: "operation_make_resistance_contacts".into(), risk_chance: 0.2, extra_chance: 0.5, ..Default::default() };
    let (risk, outcome) = aoww_core::sim::operative_recruitment::operative_operation_chances(&trained, CountryId(0), &operation, &def);
    assert!((risk - 0.2).abs() < 1e-6);
    assert!((outcome - 0.55).abs() < 1e-6);
    w.people.agency[0].as_mut().unwrap().upgrades.push((upgrade as u16, 1));
    for (trait_id, mission, operation, amount) in [
        ("operative_commando", "build_intel_network", None, 600_000),
        ("operative_infiltrator", "no_mission", Some("operation_infiltrate_civilian"), 400_000),
        ("operative_master_interrogator", "counter_intelligence", None, 400_000),
        ("operative_linguist", "build_intel_network", None, 400_000),
        ("operative_well_groomed", "control_trade", None, 400_000),
        ("operative_natural_orator", "propaganda", None, 400_000),
        ("operative_demolition_expert", "no_mission", Some("operation_targeted_sabotage_industry"), 400_000),
    ] {
        accrue_operative_experience(&mut w, CountryId(0), 0, 1, mission, operation, amount);
        assert!(
            aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0).contains(&trait_id.to_owned()),
            "native gain_xp_leader awards {trait_id}"
        );
    }
    assert_eq!(
        operative_trait_condition(
            &w,
            w.st.intel_data.operative_traits["operative_infiltrator"].gain_xp_leader.as_ref().unwrap(),
            CountryId(0),
            1,
            "no_mission",
            Some("operation_make_resistance_contacts"),
            &[],
            false
        ),
        Some(true)
    );
    assert!(operative_lifecycle_valid(&w));
    let loc = std::fs::read_to_string(dir.join("localisation/english/operatives_l_english.yml")).unwrap();
    assert!(loc.lines().any(|line| line.contains("OPERATIVE_CAPTURED_DAYS_REMAINING") && line.contains("killed if not rescued")));
}
