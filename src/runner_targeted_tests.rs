//! Runner receipt/order tests for targeted commands while paused.
use super::*;
use crate::sim::CountryId;
use crate::sim::{Command, TargetedFeedback, WarMode};
use crate::targeted_decision_candidates::TargetId;

#[test]
fn targeted_runner_serializes_double_click_feedback_and_save_after_launch() {
    let data = crate::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    Arc::get_mut(&mut world.st).unwrap().targeted_decisions = Arc::new(crate::targeted_decision_data::TargetedDecisionData::from_str(
        "fixture",
        "cat = { d = { targets = { BBB CCC } cost = 10 } }",
    ));
    world.politics.political_power[0] = 100_00;
    world.session.human_country = Some(0);
    let mut loaded = world.clone();
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    runner.player.store(0, Ordering::Relaxed);
    let command = Command::Country(crate::sim::CountryCommand::TakeTargetedDecision {
        owner: CountryId(0),
        category: "cat".into(),
        decision: "d".into(),
        target: TargetId::Country(1),
    });
    runner.command(command.clone());
    runner.command(command);
    let path = std::env::temp_dir().join(format!("aoww-targeted-runner-{}.aoww", std::process::id()));
    runner.command(Command::Country(crate::sim::CountryCommand::SaveGame { path: path.display().to_string() }));
    let ticket = runner.barrier();
    let started = Instant::now();
    loop {
        if runner.published.lock().unwrap().completed_ticket >= ticket {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    let p = runner.published.lock().unwrap();
    assert_eq!(p.world.politics.political_power[0], 90_00);
    assert_eq!(p.targeted_feedback, [(0, TargetedFeedback::Started(10)), (0, TargetedFeedback::Rejected)]);
    assert_eq!(p.player_revision, 1, "refused retry cannot advance semantic revision");
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&p.world));
    assert_eq!(loaded.statecraft.targeted.uses, p.world.statecraft.targeted.uses);
}
