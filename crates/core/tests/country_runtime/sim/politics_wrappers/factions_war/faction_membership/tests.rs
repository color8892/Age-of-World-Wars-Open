use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::WarMode;
use crate::sim::World;
use crate::testkit::script;
use aoww_core::sim::test_runtime::can_kick_faction;
use aoww_core::sim::test_runtime::faction_reinvite_allowed;
use aoww_core::sim::test_runtime::note_faction_join;
use aoww_core::sim::test_runtime::reset_faction_rule_fixture;
use aoww_core::testkit::steps::set_faction_rule;
use std::sync::Arc;

fn fixture() -> World {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.diplomacy.factions.leader.fill(None);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    reset_faction_rule_fixture(&mut w);
    w.diplomacy.subjects.overlord[1] = None;
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut w.st).faction_rule_defs);
    defs.rules.insert(
        "dismiss_test".into(),
        crate::faction_rules::FactionRuleDef {
            kind: "dismissal_rules".into(),
            dismiss: Some(script("has_country_flag = dismissed")),
            ..Default::default()
        },
    );
    defs.rules.insert(
        "join_test".into(),
        crate::faction_rules::FactionRuleDef {
            kind: "joining_rules".into(),
            joining: Some(script("has_government = FROM")),
            ..Default::default()
        },
    );
    w
}

#[test]
fn actual_kick_command_checks_rule_membership_truce_and_reinvite() {
    let mut w = fixture();
    assert!(can_kick_faction(&w, 0, 1).is_ok(), "historical unknown dates are exempt");
    note_faction_join(&mut w, 1);
    w.day = 89;
    assert!(can_kick_faction(&w, 0, 1).is_err());
    w.day = 90;
    assert!(set_faction_rule(&mut w, CountryId(0), "dismiss_test"));
    assert!(can_kick_faction(&w, 0, 1).is_err());
    w.script_vars.flags[1].insert("dismissed".into());
    assert!(can_kick_faction(&w, 0, 1).is_ok());
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Diplomacy(crate::sim::DiplomacyCommand::KickFaction { owner: CountryId(0), target: 1 }),
    );
    assert_eq!(w.diplomacy.factions.leader[1], None);
    assert_eq!(w.diplomacy.factions.joined_day[1], None);
    assert!(w.diplomacy.truces.iter().any(|&(a, b, until, _)| a == 0 && b == 1 && until == 150));
    assert!(!faction_reinvite_allowed(&w, 0, 1));
    w.day = 180;
    assert!(faction_reinvite_allowed(&w, 0, 1));
}
