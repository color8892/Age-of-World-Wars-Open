//! Named operative recruitment in the world: script entry, the player's recruit, daily delivery
//! into the agency, current-format saves and the real `create_operative_leader` candidates.
use aoww_core::save::Bin;
use aoww_core::sim::World;
#[cfg(test)]
use aoww_core::sim::operative_recruitment::operative_identity_status;
use aoww_core::sim::operative_recruitment::recruit_candidate;
use aoww_core::sim::{Agency, Command, CountryId, Operative, RunningOperation, WarMode};
use std::sync::Arc;

use aoww_core::testkit::script;

/// A synthetic world whose country 0 has a created agency with one slot.
fn with_agency() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.people.agency[0] = Some(Agency { created: true, ..Default::default() });
    w
}

fn leader(name: &str, bypass: &str) -> aoww_core::pdx::Script {
    script(&format!(r#"create_operative_leader = {{ name = "{name}" traits = {{ operative_seducer }} bypass_recruitment = {bypass} }}"#))
}

fn names(w: &World, c: u16) -> Vec<String> {
    w.intel.recruitment.pool().list_candidates(c).iter().filter_map(|k| k.spec.name.as_ref().cloned()).collect()
}

fn write_file(w: &mut World, name: &str) -> std::path::PathBuf {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(w, &mut b);
    let path = std::env::temp_dir().join(format!("aoww-recruitment-{name}-{}.aoww", std::process::id()));
    aoww_core::save::write(&path, b.written().unwrap()).unwrap();
    path
}

#[test]
fn script_candidates_enter_the_pool_or_the_agency_by_bypass_recruitment() {
    let mut w = with_agency();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Nancy Wake", "no"), 0);
    assert_eq!(names(&w, 0), ["Nancy Wake"], "`no` waits in the pool");
    assert!(w.people.agency[0].as_ref().unwrap().operatives.is_empty());

    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Witold Pilecki", "yes"), 0);
    let a = w.people.agency[0].as_ref().unwrap();
    assert_eq!(a.operatives.len(), 1, "`yes` joins at once");
    let o = &a.operatives[0];
    assert!(o.ready && o.identity.is_some());
    assert_eq!(aoww_core::sim::operative_recruitment::operative_name(&w, CountryId(0), o), Some("Witold Pilecki"));

    // A scripted operative also joins beyond the agency's slots, as before.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Second", "yes"), 0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operatives.iter().map(|o| o.slot).collect::<Vec<_>>(), [0, 1]);

    // Missing or unknown `bypass_recruitment` does nothing.
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(r#"create_operative_leader = { name = "X" }"#), 0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(r#"create_operative_leader = { name = "Y" bypass_recruitment = maybe }"#),
        0,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn a_recruit_holds_its_slot_and_joins_after_the_recruitment_days() {
    let mut w = with_agency();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Nancy Wake", "no"), 0);
    let id = w.intel.recruitment.pool().list_candidates(0)[0].id.0;
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitCandidate { owner: CountryId(0), candidate: id }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitCandidate { owner: CountryId(0), candidate: id })],
    );
    assert!(names(&w, 0).is_empty(), "the candidate leaves the pool");
    assert_eq!(w.intel.recruitment.in_flight_slots(0).into_iter().collect::<Vec<_>>(), [0]);
    // A repeated click and an anonymous recruit into the held slot change nothing.
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitCandidate { owner: CountryId(0), candidate: id }),
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(0), slot: 0 }),
        ],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.people.agency[0].as_ref().unwrap().operatives.is_empty());

    let days = w.st.defines.operative_recruitment_days;
    for _ in 1..days {
        aoww_core::testkit::steps::tick_intel(&mut w);
    }
    assert!(w.people.agency[0].as_ref().unwrap().operatives.is_empty(), "not before day {days}");
    aoww_core::testkit::steps::tick_intel(&mut w);
    let a = w.people.agency[0].as_ref().unwrap();
    assert_eq!(a.operatives.len(), 1);
    assert_eq!(aoww_core::sim::operative_recruitment::operative_name(&w, CountryId(0), &a.operatives[0]), Some("Nancy Wake"));
    assert_eq!(w.intel.recruitment.in_flight_count(0), 0);
}

#[test]
fn recruits_are_refused_without_an_agency_or_a_free_slot_and_across_countries() {
    let mut w = with_agency();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("A", "no"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("B", "no"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("C", "no"), 1);
    let ids: Vec<u64> = w.intel.recruitment.pool().list_candidates(0).iter().map(|k| k.id.0).collect();
    let other = w.intel.recruitment.pool().list_candidates(1)[0].id.0;
    assert_eq!(
        recruit_candidate(&mut w, CountryId(0), other),
        Err(aoww_core::operative_recruitment_runtime::PlayerRecruitError::CandidateNotFound(
            aoww_core::operative_recruitment_pool::CandidateId(other)
        ))
    );
    assert!(matches!(
        recruit_candidate(&mut w, CountryId(1), other),
        Err(aoww_core::operative_recruitment_runtime::PlayerRecruitError::AgencyNotCreated)
    ));
    assert_eq!(recruit_candidate(&mut w, CountryId(0), ids[0]), Ok(()));
    assert!(
        matches!(
            recruit_candidate(&mut w, CountryId(0), ids[1]),
            Err(aoww_core::operative_recruitment_runtime::PlayerRecruitError::NoAvailableSlot { .. })
        ),
        "one slot, held by the first recruit"
    );
    assert_eq!(names(&w, 0), ["B"], "a refused candidate stays in the pool");
}

#[test]
fn recruitment_round_trips_through_a_current_save() {
    let mut w = with_agency();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Pooled", "no"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Recruiting", "no"), 0);
    let id = w.intel.recruitment.pool().list_candidates(0)[1].id.0;
    recruit_candidate(&mut w, CountryId(0), id).unwrap();
    // A scripted operative takes the next slot past the recruit in progress.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Delivered", "yes"), 0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operatives[0].slot, 1);
    let path = write_file(&mut w, "roundtrip");
    let (mut loaded, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(loaded.intel.recruitment, w.intel.recruitment, "pool, recruits in progress, identities and generators");
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let o = &loaded.people.agency[0].as_ref().unwrap().operatives[0];
    assert_eq!(aoww_core::sim::operative_recruitment::operative_name(&loaded, CountryId(0), o), Some("Delivered"));
}

#[test]
fn a_save_whose_operative_names_an_unknown_identity_is_refused() {
    for case in 0..2 {
        let mut w = with_agency();
        aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Delivered", "yes"), 0);
        let a = w.people.agency[0].as_mut().unwrap();
        match case {
            0 => a.operatives[0].identity = Some(99),
            _ => {
                let twin = a.operatives[0].clone();
                a.operatives.push(Operative { slot: 1, ..twin });
            }
        }
        let path = write_file(&mut w, &format!("corrupt{case}"));
        let (mut loaded, _) = aoww_core::testkit::world(WarMode::None);
        assert!(aoww_core::sim::save_state::load_from(&mut loaded, &path).is_err(), "case {case}");
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_candidates_keep_their_identity_through_a_save() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let eng = data.tag("ENG").unwrap();
    // Britain's history adds Nancy Wake to the pool.
    let pool = names(&w, eng);
    assert!(pool.iter().any(|n| n == "Nancy Wake"), "ENG pool: {pool:?}");
    // Poland's focus adds Witold Pilecki straight to the agency.
    let pol = data.tag("POL").unwrap();
    w.people.agency[pol as usize] = Some(Agency { created: true, ..Default::default() });
    let path = aoww_core::testkit::game_dir().unwrap().join("common/national_focus/poland.txt");
    let text = aoww_core::pdx::read_text(&path).unwrap();
    let (root, _) = aoww_core::pdx::parse(&text);
    let mut blocks = Vec::new();
    aoww_core::operative_recruitment_pool::find_create_operative_leader_blocks(&root, &mut blocks);
    let pilecki = blocks.iter().find(|b| b.get_str("name").is_some_and(|n| n.contains("Pilecki"))).expect("Pilecki in poland.txt");
    let block = aoww_core::pdx::Script::from_block(pilecki, &Default::default());
    aoww_core::sim::operative_recruitment::create_operative_leader(&mut w, CountryId(pol), &block).unwrap();
    let o = w.people.agency[pol as usize].as_ref().unwrap().operatives[0].clone();
    assert!(aoww_core::sim::operative_recruitment::operative_name(&w, CountryId(pol), &o).is_some_and(|n| n.contains("Pilecki")));
    let path = write_file(&mut w, "real");
    let (mut loaded, _) = aoww_core::testkit::real_world(WarMode::None).unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(loaded.intel.recruitment, w.intel.recruitment, "specs rebuilt from their saved scripts are equal");
}

fn add_test_operation(w: &mut World, id: &str, risk: f32, bonus: f32) -> usize {
    let st = Arc::get_mut(&mut w.st).unwrap();
    let intel = Arc::make_mut(&mut st.intel_data);
    let index = intel.operations.len();
    intel.operations.push(aoww_core::intelligence::OperationDef {
        id: id.into(),
        days: 1,
        operatives: 1,
        risk_chance: risk,
        extra_chance: bonus,
        ..Default::default()
    });
    index
}

fn add_trait(w: &mut World, risk: f32, bonus: f32) {
    let st = Arc::get_mut(&mut w.st).unwrap();
    Arc::make_mut(&mut st.intel_data).operative_traits.insert(
        "operative_seducer".into(),
        aoww_core::intelligence::OperativeTraitDef {
            modifiers: [("operation_infiltrate_risk".into(), risk), ("operation_infiltrate_outcome".into(), bonus)].into(),
            ..Default::default()
        },
    );
}

#[test]
fn recruitment_eligibility_is_shared_with_previews_and_anonymous_commands() {
    let mut w = with_agency();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Waiting", "no"), 0);
    let id = w.intel.recruitment.pool().list_candidates(0)[0].id.0;
    w.people.agency[0].as_mut().unwrap().building = Some((0, 0));
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitCandidate { owner: CountryId(0), candidate: id }),
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(0), slot: 0 }),
        ],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "upgrades reject both recruitment routes");
    assert!(!aoww_core::sim::operative_recruitment::recruitment_context(&w, 0).agency_created);
    // Immediate script delivery preserves the pre-existing bypass contract.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Immediate", "yes"), 0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operatives.len(), 1);
    w.people.agency[0].as_mut().unwrap().building = None;
    w.alive[0] = false;
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitCandidate { owner: CountryId(0), candidate: id }),
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(0), slot: 1 }),
        ],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "dead countries cannot recruit");
    assert!(!aoww_core::sim::operative_recruitment::recruitment_context(&w, u16::MAX).agency_created);
}

#[test]
fn operation_traits_average_all_participants_deduplicate_and_clamp() {
    let mut w = with_agency();
    let operation = add_test_operation(&mut w, "operation_infiltrate_civilian", 0.8, 0.4);
    add_trait(&mut w, -0.5, 0.5);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "create_operative_leader = { name = Skilled traits = { operative_seducer operative_seducer unknown_trait } bypass_recruitment = yes }",
        ),
        0,
    );
    w.people.agency[0].as_mut().unwrap().operatives.push(Operative { slot: 1, ready: true, ..Default::default() });
    let mut op = RunningOperation { def: operation as u16, target: 1, operatives: vec![0, 1], ..Default::default() };
    let chances = |w: &World, op: &RunningOperation| {
        aoww_core::sim::operative_recruitment::operative_operation_chances(w, CountryId(0), op, &w.st.intel_data.operations[operation])
    };
    let (risk, bonus) = chances(&w, &op);
    assert!((risk - 0.6).abs() < 1e-6 && (bonus - 0.5).abs() < 1e-6, "anonymous participant contributes zero");
    op.operatives.clear();
    assert_eq!(chances(&w, &op), (0.8, 0.4), "empty selection does not divide by zero");
    op.operatives = vec![1];
    assert_eq!(chances(&w, &op), (0.8, 0.4));
    op.operatives = vec![0];
    add_trait(&mut w, -10.0, 10.0);
    assert_eq!(chances(&w, &op), (0.0, 1.0));
    add_trait(&mut w, 10.0, -10.0);
    assert_eq!(chances(&w, &op), (1.0, 0.0));
    let def =
        aoww_core::intelligence::OperationDef { id: "operation_unknown".into(), risk_chance: 0.3, extra_chance: 0.2, ..Default::default() };
    assert_eq!(aoww_core::sim::operative_recruitment::operative_operation_chances(&w, CountryId(0), &op, &def), (0.3, 0.2));
}

#[test]
fn trait_probabilities_reach_the_daily_operation_outcome() {
    let mut w = with_agency();
    let operation = add_test_operation(&mut w, "operation_infiltrate_civilian", 1.0, 0.5);
    add_trait(&mut w, -1.0, 1.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Skilled", "yes"), 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation,
            target: 1,
            operatives: vec![0],
        })],
    );
    assert_eq!(w.people.agency[0].as_ref().unwrap().operations.len(), 1);
    let pp = w.politics.political_power[0];
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert_eq!(w.politics.political_power[0], pp + 2500, "guaranteed bonus survived the otherwise guaranteed capture");
    let o = &w.people.agency[0].as_ref().unwrap().operatives[0];
    assert!(o.ready && o.captured.is_none());
}

#[test]
fn capture_state_survives_saves_and_ticks_during_upgrades() {
    let mut w = with_agency();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_operative_detected_during_operation".into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![script("capture_operative = { captured_by = FROM ignore_death_chance = yes }")],
            events: Vec::new(),
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
    let operation = add_test_operation(&mut w, "operation_capture_cipher", 1.0, 0.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Captured", "yes"), 0);
    let id = w.people.agency[0].as_ref().unwrap().operatives[0].identity.unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation,
            target: 1,
            operatives: vec![0],
        })],
    );
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert_eq!(
        operative_identity_status(&w, CountryId(0), id),
        Some(aoww_core::sim::operative_recruitment::OperativeIdentityStatus::Captured(1))
    );
    let path = write_file(&mut w, "captured-status");
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let a = loaded.people.agency[0].as_mut().unwrap();
    a.building = Some((0, 0));
    a.operatives[0].days_left = 2;
    aoww_core::testkit::steps::tick_intel(&mut loaded);
    assert_eq!(loaded.people.agency[0].as_ref().unwrap().operatives[0].days_left, 1);
    aoww_core::testkit::steps::tick_intel(&mut loaded);
    // v156: without a rescue, a living captor executes the operative when the term ends;
    // the delivered identity stays archived and is never revived as Ready.
    assert_eq!(
        operative_identity_status(&loaded, CountryId(0), id),
        Some(aoww_core::sim::operative_recruitment::OperativeIdentityStatus::Removed)
    );
    assert!(loaded.people.agency[0].as_ref().unwrap().operatives.iter().all(|o| o.identity != Some(id)));
}

#[test]
fn unavailable_operatives_stop_assignments_and_dead_captors_release_them() {
    let mut w = with_agency();
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap() as u16;
    let capital = w.st.states[state as usize].capital as usize;
    Arc::make_mut(&mut w.st).vp[capital] = 15;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Held", "yes"), 0);
    let a = w.people.agency[0].as_mut().unwrap();
    a.operations.push(RunningOperation { def: u16::MAX, target: 1, operatives: vec![0], ..Default::default() });
    a.operatives[0].captured = Some(1);
    a.operatives[0].ready = false;
    a.operatives[0].days_left = 20;
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::AssignOperativesAt {
                owner: CountryId(0),
                target: 1,
                state,
                operatives: vec![0],
            }),
            Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 }),
        ],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.alive[1] = false;
    aoww_core::testkit::steps::tick_intel(&mut w);
    let o = &w.people.agency[0].as_ref().unwrap().operatives[0];
    assert!(o.ready && o.captured.is_none() && o.days_left == 0);
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(0),
            target: 1,
            state,
            operatives: vec![0],
        })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "dead targets are refused");
}

#[test]
fn removal_cleans_preparations_retains_archive_and_never_revives_on_slot_reuse() {
    let mut w = with_agency();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("First", "yes"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Second", "yes"), 0);
    let id = w.people.agency[0].as_ref().unwrap().operatives[0].identity.unwrap();
    let a = w.people.agency[0].as_mut().unwrap();
    a.operations = vec![
        RunningOperation { def: u16::MAX, target: 1, operatives: vec![0, 1], ..Default::default() },
        RunningOperation { def: 0, target: 1, operatives: vec![0], ..Default::default() },
    ];
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 })],
    );
    assert_eq!(
        operative_identity_status(&w, CountryId(0), id),
        Some(aoww_core::sim::operative_recruitment::OperativeIdentityStatus::Removed)
    );
    let a = w.people.agency[0].as_ref().unwrap();
    assert_eq!(a.operations.len(), 1);
    assert_eq!(a.operations[0].operatives, [1]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &leader("Replacement", "yes"), 0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operatives.last().unwrap().slot, 0);
    let path = write_file(&mut w, "removed-status");
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(
        operative_identity_status(&loaded, CountryId(0), id),
        Some(aoww_core::sim::operative_recruitment::OperativeIdentityStatus::Removed)
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(loaded.intel.recruitment.delivered_count(0), 3);
}
