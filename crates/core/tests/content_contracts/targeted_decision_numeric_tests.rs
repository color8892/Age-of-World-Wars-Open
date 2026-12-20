use aoww_core::modifiers::numeric::{Context, Lookup, Registry, Source};
use aoww_core::targeted_decision_data::TargetedDecisionData;

fn id(key: &str) -> u32 {
    let Lookup::Registered(descriptor) = Registry::default().lookup(key) else { panic!("registered key {key}") };
    descriptor.id
}

#[test]
fn targeted_numeric_rows_keep_original_constants_duplicates_and_definition_order() {
    let data = TargetedDecisionData::from_str(
        "common/decisions/precise.txt",
        r#"
        @precise = 0.200019
        @precise = 9
        category = {
            decision = {
                targets = { BBB }
                targeted_modifier = { tag = FROM license_production_speed = @precise }
                targeted_modifier = { tag = BBB license_production_speed = 0.100019 license_production_speed = 20.000019 }
            }
            mission = {
                targets = { BBB }
                days_mission_timeout = 5
                targeted_modifier = { tag = BBB attack_bonus_against = 0.350000000123 }
            }
        }
    "#,
    );
    let record = data.find_record("category", "decision").unwrap();
    let rows = record.native_targeted_modifiers().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().map(|r| r.ordinal).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(rows[0].source_id, "category/decision");
    assert_eq!(rows[0].source_file, "common/decisions/precise.txt");
    assert_eq!(rows[0].block.get_str("tag"), Some("FROM"));
    assert_eq!(rows[0].block.get("license_production_speed").unwrap().original_scalar(), Some("@precise"));
    assert_eq!(rows[0].constants["@precise"], "0.200019", "native constant table retains the first declaration");
    let registry = Registry::default();
    let first = Source::parse(&rows[0].block, &rows[0].constants, &registry, Context::Targeted).unwrap();
    let second = Source::parse(&rows[1].block, &rows[1].constants, &registry, Context::Targeted).unwrap();
    assert_eq!(first.rows.raw(id("license_production_speed")), Some(20_001));
    assert_eq!(second.rows.raw(id("license_production_speed")), Some(2_000_001));
    assert_eq!(rows[1].block.items.iter().filter(|i| i.key.as_deref() == Some("license_production_speed")).count(), 2);
    let mission = data.find_record("category", "mission").unwrap();
    assert!(mission.is_mission());
    let row = &mission.native_targeted_modifiers().unwrap()[0];
    assert_eq!(
        Source::parse(&row.block, &row.constants, &registry, Context::Targeted).unwrap().rows.raw(id("attack_bonus_against")),
        Some(35_000)
    );
}

#[test]
fn malformed_targeted_numeric_rows_are_unresolved_instead_of_known_empty() {
    let data = TargetedDecisionData::from_str(
        "malformed.txt",
        r#"
        category = {
            empty = { targets = { BBB } }
            malformed = {
                targets = { BBB }
                targeted_modifier = bad_scalar
                targeted_modifier = { tag = BBB attack_bonus_against = 0.1 }
            }
            wrong_operator = { targets = { BBB } targeted_modifier > { tag = BBB attack_bonus_against = 0.2 } }
        }
    "#,
    );
    assert!(data.find_record("category", "empty").unwrap().native_targeted_modifiers().unwrap().is_empty());
    let malformed = data.find_record("category", "malformed").unwrap();
    assert!(malformed.native_targeted_modifiers().is_err());
    assert_eq!(malformed.targeted_modifiers[0].ordinal, 1, "a malformed prefix cannot renumber later source rows");
    assert!(data.find_record("category", "wrong_operator").unwrap().native_targeted_modifiers().is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn installed_targeted_decision_numeric_payload_reaches_raw_numeric_decoder() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let data = TargetedDecisionData::load(&dir).unwrap();
    let record = data.find_record("GRE_hellenic_academy_category", "GRE_anti_german_stratagems").unwrap();
    let rows = record.native_targeted_modifiers().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].block.get_str("tag"), Some("GER"));
    let numeric = Source::parse(&rows[0].block, &rows[0].constants, &Registry::default(), Context::Targeted).unwrap();
    assert_eq!(numeric.rows.raw(id("attack_bonus_against")), Some(5_000));
    assert_eq!(numeric.rows.raw(id("defense_bonus_against")), Some(15_000));
}
