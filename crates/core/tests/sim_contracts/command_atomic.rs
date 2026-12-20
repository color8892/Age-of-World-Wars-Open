//! `World::apply_commands_atomic`: a rejected batch changes nothing, an accepted one applies fully.
use aoww_core::sim::{ArmyCommand, Command, CountryId, WarMode};
use aoww_core::testkit::{synthetic_world, world_bytes};

fn create_army() -> Command {
    Command::Army(ArmyCommand::CreateArmy { owner: CountryId(0), name: "Atomic".into() })
}

fn unknown_template() -> Command {
    Command::Army(ArmyCommand::DeleteTemplate { owner: CountryId(0), index: u8::MAX })
}

#[test]
fn rejected_batch_leaves_the_world_untouched_while_the_plain_batch_keeps_the_accepted_part() {
    let (mut atomic, _) = synthetic_world(WarMode::None);
    let mut plain = atomic.clone();
    let mut probe = atomic.clone();
    assert!(
        aoww_core::sim::world_commands::try_apply_command(&mut probe, &create_army()).is_ok(),
        "the first command must be valid on its own"
    );
    assert!(
        aoww_core::sim::world_commands::try_apply_command(&mut probe, &unknown_template()).is_err(),
        "the second command must be refused on its own"
    );

    let before = world_bytes(&atomic);
    let outcome = aoww_core::sim::world_commands::apply_commands_atomic(&mut atomic, &[create_army(), unknown_template()]);
    assert_eq!(outcome.attempted, 2);
    assert_eq!(outcome.rejected.len(), 1);
    assert_eq!(outcome.rejected[0].0, 1, "the report names the refused command by index");
    assert!(world_bytes(&atomic) == before, "a refused atomic batch must not change the world");

    let outcome = aoww_core::sim::world_commands::apply_commands(&mut plain, &[create_army(), unknown_template()]);
    assert_eq!(outcome.rejected.len(), 1);
    assert!(world_bytes(&plain) != before, "the plain batch keeps the accepted command");
}

#[test]
fn accepted_batch_is_applied_as_the_plain_batch_would() {
    let (mut atomic, _) = synthetic_world(WarMode::None);
    let mut plain = atomic.clone();
    let before = world_bytes(&atomic);
    let outcome = aoww_core::sim::world_commands::apply_commands_atomic(&mut atomic, &[create_army()]);
    assert!(outcome.rejected.is_empty());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut plain, &[create_army()]);
    assert!(world_bytes(&atomic) != before);
    assert!(world_bytes(&atomic) == world_bytes(&plain), "the atomic path must end in the same state");
}

#[test]
fn a_refused_player_command_restores_the_world_and_an_accepted_one_applies() {
    let (mut w, _) = synthetic_world(WarMode::None);
    let before = world_bytes(&w);
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &unknown_template()).is_err());
    assert!(world_bytes(&w) == before, "a refused player command must leave the save bytes unchanged");
    assert!(aoww_core::sim::world_commands::try_apply_command(&mut w, &create_army()).is_ok());
    assert!(world_bytes(&w) != before, "an accepted player command applies");
}

#[test]
fn training_edits_apply_together_and_stale_resize_rolls_back() {
    use aoww_core::sim::{CommandError, EconomyCommand, world_commands::apply_commands_atomic};
    let (mut w, _) = synthetic_world(WarMode::None);
    let owner = CountryId(0);
    w.training_state.training[0].clear();
    let state = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(&w, s) == owner).unwrap() as u32;
    let recruit = Command::Economy(EconomyCommand::Recruit { owner, template: 0, count: 2 });
    let priority = |priority| Command::Economy(EconomyCommand::SetTrainingPriority { owner, index: 0, count: 2, priority });
    let location = Command::Economy(EconomyCommand::SetTrainingLocation { owner, index: 0, count: 2, state });
    let resize = |count, increase| Command::Economy(EconomyCommand::ResizeTrainingRun { owner, index: 0, count, increase });
    let outcome = apply_commands_atomic(&mut w, &[recruit, priority(2), location, resize(2, true)]);
    assert!(outcome.rejected.is_empty(), "{:?}", outcome.rejected);
    let q = &w.training_state.training[0];
    assert_eq!(q.len(), 3);
    assert!(q.iter().all(|t| t.priority == 2 && t.deploy_state == state));
    let before = world_bytes(&w);
    let outcome = apply_commands_atomic(&mut w, &[priority(0), resize(3, false)]);
    assert!(matches!(outcome.rejected.as_slice(), [(1, CommandError::Stale("training run changed"))]));
    assert_eq!(world_bytes(&w), before);
    assert!(apply_commands_atomic(&mut w, &[resize(3, false)]).rejected.is_empty());
    assert_eq!(w.training_state.training[0].len(), 2);
}

#[test]
fn railway_segments_respect_existing_queue_and_reject_a_full_route() {
    use aoww_core::sim::{EconomyCommand, world_commands::try_apply_command};
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    let max = w.st.defines.max_railway_level;
    let build = |levels| Command::Economy(EconomyCommand::BuildRailway { owner: CountryId(0), start: 1, target: 25, levels });
    assert!(try_apply_command(&mut w, &build(0)).is_err());
    assert!(w.production.build_queue[0].is_empty());
    try_apply_command(&mut w, &build(1)).unwrap();
    assert_eq!(w.production.build_queue[0].len(), 2);
    try_apply_command(&mut w, &build(u8::MAX)).unwrap();
    let queue = &w.production.build_queue[0];
    assert_eq!(queue.len(), 2 * usize::from(max));
    for (a, b) in [(1, 13), (13, 25)] {
        let levels: Vec<_> = queue.iter().filter(|p| (p.province, p.target_province) == (a, b)).map(|p| p.rail_level).collect();
        assert_eq!(levels, (1..=max).collect::<Vec<_>>());
    }
    let before = world_bytes(&w);
    assert!(try_apply_command(&mut w, &build(1)).is_err());
    assert!(world_bytes(&w) == before);
}

#[test]
fn colonial_recruitment_checks_manpower_and_reuses_the_copied_template() {
    use aoww_core::sim::{EconomyCommand, world_commands::try_apply_command};
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    let recruit = Command::Economy(EconomyCommand::RecruitColonial { owner: CountryId(0), subject: CountryId(1), template: 0, count: 2 });
    let templates = w.training_state.templates[0].len();
    assert!(try_apply_command(&mut w, &recruit).is_err());
    w.diplomacy.subjects.overlord[1] = Some(0);
    w.diplomacy.subjects.autonomy_state[1] = "autonomy_colony".into();
    assert!(try_apply_command(&mut w, &recruit).is_err());
    assert_eq!(w.training_state.templates[0].len(), templates);
    assert!(w.training_state.training[0].is_empty());
    let tiers = &mut std::sync::Arc::make_mut(&mut w.st).autonomy_states;
    tiers.iter_mut().find(|t| t.id == "autonomy_colony").unwrap().manpower_share = 0.7;
    try_apply_command(&mut w, &recruit).unwrap();
    try_apply_command(&mut w, &recruit).unwrap();
    assert_eq!(w.training_state.templates[0].len(), templates + 1);
    let queue = &w.training_state.training[0];
    assert_eq!(queue.len(), 4);
    assert!(queue.iter().all(|t| t.colonial_from == Some(1) && usize::from(t.template_id) == templates));
}

#[test]
fn missing_design_or_trait_organization_is_rejected_before_mutating_the_world() {
    use aoww_core::sim::{CommandError, EconomyCommand, world_commands::try_apply_command};
    let (mut w, _) = synthetic_world(WarMode::None);
    let owner = CountryId(0);
    let before = world_bytes(&w);
    let design = EconomyCommand::CreatePlayerDesignWithMio {
        owner,
        equipment: "missing".into(),
        name: "fixture".into(),
        parent: None,
        modules: Default::default(),
        upgrades: Default::default(),
        organization: Some("unknown".into()),
    };
    let unlock = EconomyCommand::UnlockMioTrait { owner, organization: "unknown".into(), trait_token: "missing".into() };
    for (command, label) in [(design, "design organization"), (unlock, "trait organization")] {
        assert_eq!(try_apply_command(&mut w, &Command::Economy(command)), Err(CommandError::NotFound(label)));
        assert!(world_bytes(&w) == before);
    }
}
