//! Raw `apply_command` dispatch and diagnostic side-effect guard.
use super::{AirNavyCommand, Command, CommandError, CountryId, EconomyCommand, IntelligenceCommand, LicenseSource, WarMode};
use crate::testkit::world;
use aoww_core::sim::test_runtime::apply_command;

#[test]
fn command_dispatch_propagates_domain_rejections() {
    let (mut w, _) = world(WarMode::None);
    for (command, reason) in [
        (
            Command::Diplomacy(crate::sim::DiplomacyCommand::RequestProductionLicense {
                owner: CountryId(0),
                seller: CountryId(u16::MAX),
                source: LicenseSource::Equipment { design: u32::MAX },
                cost_factor: 1.0,
            }),
            CommandError::Invalid("invalid production license countries"),
        ),
        (
            Command::Economy(crate::sim::EconomyCommand::DeriveAircraftDesign {
                owner: CountryId(0),
                parent: u32::MAX,
                name: "Missing parent".into(),
                modules: Default::default(),
                mio: None,
            }),
            CommandError::Invalid("parent aircraft is not owned by country"),
        ),
        (
            Command::Economy(crate::sim::EconomyCommand::CancelCatalogConstruction { owner: CountryId(0), index: u16::MAX }),
            CommandError::not_found("catalog project no longer exists"),
        ),
    ] {
        assert_eq!(apply_command(&mut w, &command), Err(reason), "{command:?}");
    }
}

#[test]
fn rejected_commands_avoid_silent_no_ops_and_diagnostic_side_effects() {
    let (mut w, _) = world(WarMode::None);
    let before_failures = w.event_queue.script_reward_failures.clone();
    let cancel_catalog = Command::Economy(EconomyCommand::CancelCatalogConstruction { owner: CountryId(0), index: u16::MAX });
    assert_eq!(apply_command(&mut w, &cancel_catalog), Err(CommandError::not_found("catalog project no longer exists")));
    assert_eq!(w.event_queue.script_reward_failures, before_failures, "rejected catalog command must not mutate script_reward_failures");

    let cancel_upgrade = Command::Intelligence(IntelligenceCommand::CancelAgencyUpgrade { owner: CountryId(0) });
    assert_eq!(apply_command(&mut w, &cancel_upgrade), Err(CommandError::NotFound("agency")));

    let disband_missing = Command::AirNavy(AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: u32::MAX });
    assert_eq!(apply_command(&mut w, &disband_missing), Err(CommandError::NotFound("owned air wing")));
}
