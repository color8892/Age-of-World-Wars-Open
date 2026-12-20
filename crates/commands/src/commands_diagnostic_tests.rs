use super::{ArmyCommand, Command, CountryId, OperationsCommand};

#[test]
fn failure_context_identifies_special_project_target() {
    let command = Command::Operations(OperationsCommand::StartSpecialProject { owner: CountryId(7), facility: 42, project: 19 });
    assert_eq!(command.failure_context(), "Operations::StartSpecialProject { owner: 7, facility: 42, project: 19 }");
    assert_eq!(format!("{command:?}"), "StartSpecialProject { owner: 7, facility: 42, project: 19 }");
}

#[test]
fn failure_context_bounds_large_lists_and_unicode() {
    let command = Command::Army(ArmyCommand::Move { owner: CountryId(3), divisions: vec![u32::MAX; 100_000], target: 17 });
    let context = command.failure_context();
    assert!(context.starts_with("Army::Move { owner: 3,"));
    assert!(context.len() <= 256);
    assert!(context.ends_with("..."));

    let command = Command::Army(ArmyCommand::CreateArmy { owner: CountryId(3), name: "軍".repeat(100_000) });
    let context = command.failure_context();
    assert!(context.starts_with("Army::CreateArmy { owner: 3,"));
    assert!(context.len() <= 256);
    assert!(context.ends_with("..."));
}
