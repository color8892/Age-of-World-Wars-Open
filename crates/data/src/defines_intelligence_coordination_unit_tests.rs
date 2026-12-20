use super::*;
fn sections() -> HashMap<String, HashMap<String, String>> {
    [
        (
            "NOPERATIVES".into(),
            [
                ("BECOME_SPYMASTER_MIN_UPGRADES".into(), "3".into()),
                ("BECOME_SPYMASTER_PP_COST".into(), "50".into()),
                ("BECOME_SPYMASTER_FI_COST".into(), "1".into()),
                ("OPERATIVE_SLOTS_FROM_FACTION_MEMBERS_FOR_SPY_MASTER".into(), "0,0,0.25,10,0.5,50".into()),
            ]
            .into(),
        ),
        ("NDIPLOMACY".into(), [("ASSUME_FACTION_SPYMASTER_COOLDOWN_DAYS".into(), "180".into())].into()),
    ]
    .into()
}
#[test]
fn typed_loader_retains_native_units_and_missing_stays_unavailable() {
    let rules = from_sections(&sections()).unwrap().unwrap();
    assert_eq!(rules.pp_cost, 5000);
    assert_eq!(rules.member_slots, vec![(0.0, 0), (0.25, 10), (0.5, 50)]);
    assert!(from_sections(&Default::default()).unwrap().is_none());
    let mut missing = sections();
    missing.get_mut("NOPERATIVES").unwrap().remove("BECOME_SPYMASTER_FI_COST");
    assert!(from_sections(&missing).unwrap().is_none());
}
#[test]
fn malformed_and_ambiguous_slot_tables_or_nonfinite_costs_are_rejected() {
    for (key, value) in [
        ("OPERATIVE_SLOTS_FROM_FACTION_MEMBERS_FOR_SPY_MASTER", "0,0,0.25"),
        ("OPERATIVE_SLOTS_FROM_FACTION_MEMBERS_FOR_SPY_MASTER", "0,10,0.25,10"),
        ("OPERATIVE_SLOTS_FROM_FACTION_MEMBERS_FOR_SPY_MASTER", "0,0,nan,50"),
        ("BECOME_SPYMASTER_FI_COST", "nan"),
        ("BECOME_SPYMASTER_MIN_UPGRADES", "1.5"),
    ] {
        let mut source = sections();
        source.get_mut("NOPERATIVES").unwrap().insert(key.into(), value.into());
        assert!(from_sections(&source).is_err());
    }
}
