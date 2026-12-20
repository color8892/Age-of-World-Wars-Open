//! The public player entry and best-effort batch contract.
use aoww_core::sim::{Command, CommandError, CountryCommand, CountryId, EconomyCommand, EquipmentType, IntelligenceCommand, WarMode};
use aoww_core::testkit::{world, world_bytes};

#[test]
fn player_command_entry_preserves_full_save_bytes_when_preflight_rejects() {
    let (mut w, _) = world(WarMode::None);
    w.people.agency[0] = None;
    for (command, expected, reason) in [
        (
            Command::Economy(EconomyCommand::AddProductionLine {
                owner: CountryId(0),
                equipment_type: EquipmentType::InfantryWeapons,
                factories: u32::MAX,
            }),
            CommandError::Insufficient("military factories"),
            "not enough military factories",
        ),
        (
            Command::Intelligence(IntelligenceCommand::CancelAgencyCreation { owner: CountryId(0) }),
            CommandError::Conflict("agency is not being created"),
            "agency is not being created",
        ),
    ] {
        let before = world_bytes(&w);
        let err = aoww_core::sim::world_commands::try_apply_command(&mut w, &command).unwrap_err();
        assert_eq!(err, expected, "{command:?}");
        assert_eq!(err.to_string(), reason, "{command:?}");
        assert_eq!(world_bytes(&w), before, "rejected player command changed saved state: {command:?}");
    }
}

#[test]
fn command_batch_preserves_error_indexes_and_continues_later_valid_commands() {
    let (mut w, _) = world(WarMode::None);
    w.focus.manual.fill(false);
    w.session.human_country = None;
    let outcome = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(CountryCommand::ManualFocus { owner: CountryId(0) }),
            Command::Economy(EconomyCommand::CancelCatalogConstruction { owner: CountryId(0), index: u16::MAX }),
            Command::Country(CountryCommand::SetHumanCountry { owner: CountryId(1) }),
            Command::Country(CountryCommand::SetHumanCountry { owner: CountryId(u16::MAX) }),
            Command::Country(CountryCommand::ManualFocus { owner: CountryId(1) }),
        ],
    );
    assert_eq!(outcome.attempted, 5);
    assert_eq!(
        outcome.rejected,
        vec![(1, CommandError::not_found("catalog project no longer exists")), (3, CommandError::InvalidOwner(CountryId(u16::MAX))),]
    );
    assert!(w.focus.manual[0], "successful commands before a refusal are retained");
    assert_eq!(w.session.human_country, Some(1), "the batch continues past its first refusal");
    assert!(w.focus.manual[1], "the batch continues past its last refusal");

    let before = world_bytes(&w);
    let empty = aoww_core::sim::world_commands::apply_commands(&mut w, &[]);
    assert_eq!(empty.attempted, 0);
    assert!(empty.rejected.is_empty());
    assert_eq!(world_bytes(&w), before);
}
