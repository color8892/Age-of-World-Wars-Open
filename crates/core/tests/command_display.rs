//! Public command debug formatting and refusal display contracts.
use aoww_core::sim::{Command, CommandError, CountryCommand, CountryId, EconomyCommand, OperationsCommand};

#[test]
fn command_debug_preserves_variant_names_and_payload_fields() {
    for (command, expected) in [
        (Command::Country(CountryCommand::ManualFocus { owner: CountryId(0) }), "ManualFocus { owner: 0 }"),
        (
            Command::Economy(EconomyCommand::CancelCatalogConstruction { owner: CountryId(1), index: 7 }),
            "CancelCatalogConstruction { owner: 1, index: 7 }",
        ),
        (
            Command::Operations(OperationsCommand::SetPlanSharing { owner: CountryId(2), enabled: true }),
            "SetPlanSharing { owner: 2, enabled: true }",
        ),
    ] {
        assert_eq!(format!("{command:?}"), expected);
    }
}

#[test]
fn structured_refusals_display_their_original_reason_text() {
    assert_eq!(CommandError::Conflict("design name already exists").to_string(), "design name already exists");
    assert_eq!(CommandError::Forbidden("design is obsolete").to_string(), "design is obsolete");
    assert_eq!(CommandError::Invalid("invalid production license countries").to_string(), "invalid production license countries");
    assert_eq!(
        CommandError::Stale("prepared license snapshot changed during import").to_string(),
        "prepared license snapshot changed during import"
    );
    let missing = CommandError::MissingTechnology { what: "module", items: vec!["tank_radio_1".into(), "engine_tech_1".into()] };
    assert_eq!(missing.to_string(), "design awaits module technology: tank_radio_1, engine_tech_1");
    assert_eq!(String::from(CommandError::NotFound("production license request")), "production license request not found");
}

#[test]
fn planner_registration_is_required_and_idempotent() {
    // This integration binary exercises the injected path with --no-default-features.
    #[cfg(not(any(feature = "builtin-ai", feature = "test-support")))]
    assert!(aoww_core::ai_ready().is_err());
    let planner = &aoww_sim_ai::RUNTIME;
    assert_eq!(aoww_core::install_ai(planner), Ok(()));
    assert_eq!(aoww_core::install_ai(planner), Ok(()));
    assert_eq!(aoww_core::ai_ready(), Ok(()));
}
