//! Synthetic lifecycle integration. Territory handoff is a scripted effect;
//! combat outcomes and native desktop interaction are separate acceptance scopes.
use aoww_core::diplomacy::RequestKind;
use aoww_core::sim::World;
use aoww_core::sim::peace::WarContributionKind;
use aoww_core::sim::{Command, CountryId, KINDS, PeaceAction, WarContribution, WarMode};
use aoww_core::testkit::diplomacy::finish_peace_conference;
use aoww_core::testkit::steps::record_war_contribution;
use std::sync::Arc;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    w.alive.fill(true);
    w.session.human_country = Some(0);
    w.focus.manual.fill(true);
    w.production.build_manual.fill(true);
    w.production.production_manual.fill(true);
    w.training_state.recruit_manual.fill(true);
    w.pools.manpower.fill(1_000_000);
    w.equipment.stockpiles.fill([100_000; KINDS]);
    w
}

fn restore(w: &World, _label: &str) -> World {
    let path = aoww_core::testkit::TempSave::new("occupation-flow");
    let before = aoww_core::testkit::world_bytes(w);
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(w), before, "save must not change live state");
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    loaded
}

fn take_control(w: &mut World, state: usize, tag: &str) {
    let text = format!("{} = {{ set_state_controller = {tag} }}", w.st.states[state].id);
    let (tree, errors) = aoww_core::pdx::parse(&text);
    assert!(errors.is_empty());
    aoww_core::script::effect_dispatch::run_effects(w, &aoww_core::pdx::Script::from_block(&tree, &Default::default()), 0);
}

#[test]
fn occupation_diplomacy_flow_occupation_save_white_peace_and_redeclaration() {
    let mut w = fixture();
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, None, 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 })],
    );
    assert!(w.wars.at_war(0, 1));
    let state = w.state_owner.iter().position(|&c| c == 1).unwrap();
    take_control(&mut w, state, "AAA");
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(w.state_owner[state], 1, "military control cannot annex a state");
    assert_eq!(w.occupation.state_compliance_owner[state], 0);
    assert!(w.occupation.garrison_manpower[0] > 0);
    assert!(w.occupation.state_garrison_coverage[state] > 0);
    let mut loaded = restore(&w, "occupied");
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    aoww_core::sim::world_day::try_step_day(&mut loaded).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    // The receiving human chooses the response; no AI acceptance shortcut.
    for world in [&mut w, &mut loaded] {
        world.session.human_country = Some(1);
        let _ = aoww_core::sim::world_commands::apply_commands(
            world,
            &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::SendDiplomaticRequest {
                owner: CountryId(0),
                target: 1,
                kind: RequestKind::WhitePeace,
            })],
        );
        assert_eq!(world.diplomacy.pending_diplomacy.len(), 1);
        let _ = aoww_core::sim::world_commands::apply_commands(
            world,
            &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::RespondDiplomaticRequest {
                owner: CountryId(1),
                from: 0,
                kind: RequestKind::WhitePeace,
                accept: true,
            })],
        );
        assert!(!world.wars.at_war(0, 1));
        assert_eq!(world.controller[world.st.states[state].capital as usize], 1);
        assert!(aoww_core::country_ai::diplomacy_war::war_declaration_check(world, CountryId(0), 1).unwrap_err().contains("truce"));
        aoww_core::sim::world_day::try_step_day(world).unwrap();
        assert_eq!(world.occupation.garrison_manpower[0], 0);
        assert_eq!(world.occupation.garrison_equipment[0], [0; KINDS]);
        assert_eq!(world.occupation.state_resistance[state], 0);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    let mut resumed = restore(&w, "peace");
    let until = aoww_core::sim::peace::lifecycle::truce_between(&resumed, 0, 1).unwrap().0;
    resumed.day = until;
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut resumed, CountryId(0), 1, None, 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut resumed,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 })],
    );
    assert!(resumed.wars.at_war(0, 1));
}

#[test]
fn occupation_diplomacy_flow_white_peace_clears_only_the_ended_war_score() {
    let mut w = fixture();
    w.wars.declare(0, 1);
    w.wars.declare(0, 2);
    for enemy in [1, 2] {
        w.war.war_contribution.push(WarContribution { actor: 0, enemy, score: 12.0 });
        w.countries.bombing_war_score.push(WarContribution { actor: enemy, enemy: 0, score: 4.0 });
        let state = w.state_owner.iter().position(|&c| c == enemy).unwrap();
        w.war.war_capture_credit.push((0, enemy, w.st.states[state].capital));
    }
    assert!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1).unwrap());
    assert!(w.wars.at_war(0, 2));
    assert_eq!(w.war.war_contribution.len(), 1);
    assert_eq!(w.war.war_contribution[0].enemy, 2);
    assert_eq!(w.countries.bombing_war_score.len(), 1);
    assert_eq!(w.countries.bombing_war_score[0].actor, 2);
    assert!(w.war.war_capture_credit.iter().all(|&(_, enemy, _)| enemy == 2));
    aoww_core::testkit::assert_world_unchanged!(w, assert!(!aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1).unwrap()));
    let mut loaded = restore(&w, "score");
    loaded.day = aoww_core::sim::peace::lifecycle::truce_between(&loaded, 0, 1).unwrap().0;
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut loaded, CountryId(0), 1, None, 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::DeclareWar { owner: CountryId(0), target: 1 })],
    );
    assert!(loaded.wars.at_war(0, 1));
    assert!(loaded.war.war_contribution.iter().all(|r| r.enemy != 1));
}

#[test]
fn occupation_diplomacy_flow_conference_demands_survive_checkpoint_and_end_occupation() {
    let mut w = fixture();
    w.war.peace_conference = true;
    w.wars.declare(0, 1);
    let state = w.state_owner.iter().position(|&c| c == 1).unwrap();
    take_control(&mut w, state, "AAA");
    record_war_contribution(&mut w, 0, 1, WarContributionKind::LandDamage, 1000.0);
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
    assert_eq!(w.war.peace_pending.len(), 1);
    let demand = Command::Peace(aoww_core::sim::PeaceCommand::PeaceDemand {
        owner: CountryId(0),
        defeated: 1,
        state: state as u32,
        recipient: 0,
        action: PeaceAction::Take,
    });
    assert!(aoww_core::sim::peace::peace_validate_command(&w, &demand).is_ok());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[demand]);
    let mut loaded = restore(&w, "conference");
    for world in [&mut w, &mut loaded] {
        let _ = aoww_core::sim::world_commands::apply_commands(
            world,
            &[Command::Peace(aoww_core::sim::PeaceCommand::PeaceSubmit { owner: CountryId(0), defeated: 1 })],
        );
        let _ = aoww_core::sim::world_commands::apply_commands(
            world,
            &[Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(0), defeated: 1 })],
        );
        assert!(world.war.peace_pending.is_empty());
        assert!(!world.wars.at_war(0, 1));
        assert_eq!(world.state_owner[state], 0);
        assert_eq!(world.controller[world.st.states[state].capital as usize], 0);
        assert!(!world.war.peace_capitulated[1]);
        assert!(aoww_core::testkit::diplomacy::has_truce(world, 0, 1));
        aoww_core::sim::wargoals::grant_wargoal_with_duration(world, CountryId(0), 1, None, 0).unwrap();
        assert!(aoww_core::country_ai::diplomacy_war::war_declaration_check(world, CountryId(0), 1).unwrap_err().contains("truce"));
        aoww_core::sim::world_day::try_step_day(world).unwrap();
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    restore(&loaded, "treaty");
}

#[test]
fn occupation_diplomacy_flow_limited_treaty_has_only_its_selected_truces() {
    let mut w = fixture();
    w.wars.declare(0, 1);
    w.wars.declare(0, 2);
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 1.0, "LIMITED", "LIMITED").unwrap());
    finish_peace_conference(&mut w, 1);
    assert!(!w.wars.at_war(0, 1));
    assert!(aoww_core::testkit::diplomacy::has_truce(&w, 0, 1));
    assert!(w.wars.at_war(0, 2));
    assert!(!aoww_core::testkit::diplomacy::has_truce(&w, 0, 2));
    let mut loaded = restore(&w, "limited");
    aoww_core::sim::world_day::try_step_day(&mut loaded).unwrap();
    aoww_core::sim::world_day::try_step_day(&mut w).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
}

#[test]
fn occupation_diplomacy_flow_unrepresentable_treaty_date_preserves_the_conference() {
    let mut w = fixture();
    w.wars.declare(0, 1);
    assert!(aoww_core::testkit::diplomacy::start_script_peace_conference(&mut w, 0, 1, 1.0, "LIMITED", "LIMITED").unwrap());
    w.day = u32::MAX - 1;
    let cmd = Command::Peace(aoww_core::sim::PeaceCommand::PeaceDone { owner: CountryId(0), defeated: 1 });
    assert!(aoww_core::sim::peace::peace_validate_command(&w, &cmd).unwrap_err().to_string().contains("date exhausted"));
    let before = aoww_core::testkit::world_bytes(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    finish_peace_conference(&mut w, 1);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}
