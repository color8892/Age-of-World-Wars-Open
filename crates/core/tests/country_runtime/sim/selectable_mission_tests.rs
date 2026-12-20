//! Installed Australian mission cases. Synthetic cases run in sim_contracts.
use super::Command;
use super::CountryId;
use super::WarMode;
use aoww_core::sim::MissionCompletionError;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn selectable_mission_real_data_australia_cabinet() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ast = data.tag("AST").expect("AST country must exist");

    // AST_summon_the_cabinet_mission from game-data/common/decisions/AST.txt
    let (m_idx, m_def) =
        w.st.decision_data
            .missions
            .iter()
            .enumerate()
            .find(|(_, m)| m.id == "AST_summon_the_cabinet_mission")
            .expect("AST_summon_the_cabinet_mission must be loaded from AST.txt");
    let m_idx = m_idx as u16;

    assert!(m_def.selectable, "AST_summon_the_cabinet_mission must have selectable_mission = yes");
    assert_eq!(m_def.days_mission_timeout, 180, "timeout should be 180 days from script");

    // Initially inactive
    assert!(!w.statecraft.missions.active_missions[ast as usize].iter().any(|am| am.mission_idx == m_idx));
    assert_eq!(
        crate::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(ast), m_idx),
        Err(MissionCompletionError::NotActive)
    );

    // Construct prerequisite: event triggers mission activation
    crate::sim::world_decisions::activate_mission(&mut w, CountryId(ast), "AST_summon_the_cabinet_mission");
    assert!(w.statecraft.missions.active_missions[ast as usize].iter().any(|am| am.mission_idx == m_idx));

    // Eligible for completion
    assert_eq!(crate::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(ast), m_idx), Ok(()));

    // Complete via Command
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission: m_idx }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission: m_idx })],
    );

    // Validations
    assert!(
        !w.statecraft.missions.active_missions[ast as usize].iter().any(|am| am.mission_idx == m_idx),
        "mission removed from active missions"
    );
    assert!(w.script_vars.flags[ast as usize].contains("AST_summon_the_cabinet_flag"), "complete_effect set expected flag");

    // Second execution rejected and checksum unchanged
    let before_checksum = crate::sim::world_day::checksum(&w);
    assert_eq!(
        crate::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(ast), m_idx),
        Err(MissionCompletionError::NotActive)
    );
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission: m_idx }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission: m_idx })],
    );
    assert_eq!(crate::sim::world_day::checksum(&w), before_checksum, "checksum must remain unchanged on rejection");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn selectable_mission_real_data_australia_cancel_precedence() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ast = data.tag("AST").expect("AST country must exist");
    let jap = data.tag("JAP").expect("JAP country must exist");

    // AST_japanese_war_mission from game-data/common/decisions/AST.txt (cancel_trigger = has_war_with = JAP)
    let (m_idx, m_def) =
        w.st.decision_data
            .missions
            .iter()
            .enumerate()
            .find(|(_, m)| m.id == "AST_japanese_war_mission")
            .expect("AST_japanese_war_mission must be loaded from AST.txt");
    let m_idx = m_idx as u16;

    assert!(m_def.selectable, "AST_japanese_war_mission must have selectable_mission = yes");

    // Activate mission
    crate::sim::world_decisions::activate_mission(&mut w, CountryId(ast), "AST_japanese_war_mission");
    assert_eq!(crate::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(ast), m_idx), Ok(()));

    // Trigger cancel condition: war with Japan
    w.wars.declare(ast, jap);
    assert!(w.wars.at_war(ast, jap));

    assert_eq!(
        crate::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(ast), m_idx),
        Err(MissionCompletionError::Cancelled)
    );

    let before_checksum = crate::sim::world_day::checksum(&w);
    crate::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission: m_idx }),
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission: m_idx })],
    );
    assert_eq!(crate::sim::world_day::checksum(&w), before_checksum, "cancelled mission completion rejected without world changes");
    assert!(
        w.statecraft.missions.active_missions[ast as usize].iter().any(|am| am.mission_idx == m_idx),
        "active entry retained until tick/cleanup"
    );
}
