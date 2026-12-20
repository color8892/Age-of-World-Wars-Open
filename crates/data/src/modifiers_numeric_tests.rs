use super::*;
use crate::pdx::{self, ScriptItem, ScriptValue};
use std::collections::HashMap;

fn script(text: &str) -> Script {
    Script::from_block(&pdx::parse(text).0, &HashMap::new())
}
fn source(text: &str, registry: &Registry) -> Source {
    Source::parse(&script(text), &HashMap::new(), registry, Context::NumericOnly).unwrap()
}
fn id(registry: &Registry, key: &str) -> u32 {
    let Lookup::Registered(descriptor) = registry.lookup(key) else { panic!("registered key {key}") };
    descriptor.id
}
fn merge(destination: &mut Rows, source: &Source, weight: i64) {
    destination.merge_scaled(source, weight).unwrap();
}

#[test]
fn targeted_numeric_metadata_accepts_tag_and_key_without_inventing_target_alias() {
    let registry = Registry::default();
    for selector in ["tag", "key"] {
        let block = script(&format!("{selector} = BBB attack_bonus_against = 0.100019"));
        let parsed = Source::parse(&block, &HashMap::new(), &registry, Context::Targeted).unwrap();
        assert_eq!(parsed.rows.raw(id(&registry, "attack_bonus_against")), Some(10_001));
        // Outside a targeted block the selector is just a key outside the numeric layer.
        for context in [Context::NumericOnly, Context::StaticRelation] {
            let other = Source::parse(&block, &HashMap::new(), &registry, context).unwrap();
            assert_eq!(other.ignored_names, [selector], "{context:?}");
            assert_eq!(other.rows, parsed.rows, "{context:?}");
        }
    }
    let untargeted =
        Source::parse(&script("target = BBB attack_bonus_against = 0.1"), &HashMap::new(), &registry, Context::Targeted).unwrap();
    assert_eq!(untargeted.ignored_names, ["target"], "`target` is not a selector alias and not a numeric key");
    assert_eq!(untargeted.rows.raw(id(&registry, "attack_bonus_against")), Some(10_000));
    assert!(
        Source::parse(&script("key = { tag = BBB } attack_bonus_against = 0.1"), &HashMap::new(), &registry, Context::Targeted).is_err(),
        "malformed metadata is not numeric zero"
    );
}

#[test]
fn registry_is_the_complete_key_list_in_name_order() {
    let registry = Registry::default();
    assert_eq!(fixed().ids, 666);
    assert_eq!(fixed().names.len(), 667);
    let mut ids: Vec<_> =
        fixed().names.iter().filter(|(name, _)| **name != "max_commander_army_group_size").map(|(_, descriptor)| descriptor.id).collect();
    ids.sort();
    assert!(ids.into_iter().eq(0..666), "IDs are the dense line positions of the key list");
    assert!(id(&registry, "air_detection") < id(&registry, "starting_compliance"), "keys are numbered in name order");
    let alias = registry.lookup("max_army_group_size");
    assert_eq!(alias, registry.lookup("max_commander_army_group_size"));
    assert!(matches!(alias, Lookup::Registered(_)));
    assert_eq!(registry.lookup("none"), Lookup::Unregistered);
    assert_eq!(registry.lookup("fascism_drift"), Lookup::Unregistered, "keys outside the list are not numeric-layer keys");
    assert_eq!(registry.lookup("synthetic_unregistered_name"), Lookup::Unregistered);
    let mut names: Vec<_> = fixed().names.iter().filter(|(_, d)| d.id != 0).map(|(name, d)| (d.id, *name)).collect();
    names.sort();
    names.dedup_by_key(|(id, _)| *id);
    assert!(names.windows(2).all(|pair| pair[0].1 < pair[1].1), "row order by ID is row order by key name");
}

#[test]
fn source_replaces_same_key_and_alias_and_stores_rows_in_key_order() {
    let registry = Registry::default();
    let parsed = source(
        "starting_compliance = 0.000019 max_commander_army_group_size = 4 air_detection = 2 max_army_group_size = 7 air_detection = 1 starting_compliance = -0.000019",
        &registry,
    );
    assert_eq!(
        parsed.rows.iter().copied().collect::<Vec<_>>(),
        [
            Row { id: id(&registry, "air_detection"), raw: 100_000 },
            Row { id: id(&registry, "max_army_group_size"), raw: 700_000 },
            Row { id: id(&registry, "starting_compliance"), raw: -1 },
        ]
    );
    let mut unusual = Rows::default();
    unusual.set_source_raw(u32::MAX, 3).unwrap();
    unusual.set_source_raw(1, 1).unwrap();
    unusual.set_source_raw(0x80000000, 2).unwrap();
    assert_eq!(unusual.iter().map(|row| row.id).collect::<Vec<_>>(), [1, 0x80000000, u32::MAX]);
    assert!(unusual.set_source_raw(0, 0).is_err());
    let mut aliases = Rows::default();
    merge(&mut aliases, &source("max_commander_army_group_size = 4", &registry), SCALE);
    merge(&mut aliases, &source("max_army_group_size = 7", &registry), SCALE);
    assert_eq!(aliases.iter().copied().collect::<Vec<_>>(), [Row { id: id(&registry, "max_army_group_size"), raw: 1_100_000 }]);
}

#[test]
fn source_merge_truncates_each_weighted_contribution_and_keeps_explicit_or_cancelled_zero() {
    let registry = Registry::default();
    let key = id(&registry, "starting_compliance");
    let tiny = source("starting_compliance = 0.000019", &registry);
    let mut separate = Rows::default();
    merge(&mut separate, &tiny, 50_000);
    merge(&mut separate, &tiny, 50_000);
    assert_eq!(separate.raw(key), Some(0));
    let mut combined = Rows::default();
    merge(&mut combined, &source("starting_compliance = 0.000029", &registry), 50_000);
    assert_eq!(combined.raw(key), Some(1), "sum then round is not per-source truncation");
    let mut negative = Rows::default();
    merge(&mut negative, &source("starting_compliance = -0.000019", &registry), 50_000);
    assert_eq!(negative.raw(key), Some(0), "signed division truncates toward zero");
    let mut cancelled = Rows::default();
    merge(&mut cancelled, &tiny, SCALE);
    merge(&mut cancelled, &source("starting_compliance = -0.000019", &registry), SCALE);
    assert_eq!(cancelled, separate);
    assert_eq!(cancelled.iter().count(), 1, "a cancelled key keeps its explicit zero row");
    let mut weight_zero = Rows::default();
    merge(&mut weight_zero, &tiny, 0);
    assert_eq!(weight_zero, separate, "zero weight still inserts an admitted row");
}

#[test]
fn tooltip_text_is_accepted_without_becoming_a_numeric_row() {
    let registry = Registry::default();
    let parsed = source("air_detection = 2 custom_modifier_tooltip = synthetic_tooltip", &registry);
    assert_eq!(parsed.rows.iter().copied().collect::<Vec<_>>(), [Row { id: id(&registry, "air_detection"), raw: 200_000 }]);
}

#[test]
fn raw_source_requires_original_tokens_and_constants_and_ignores_other_keys() {
    let registry = Registry::default();
    let constants = HashMap::from([("@precise".into(), "4.9999999999999999".into())]);
    let parsed = Source::parse(&script("starting_compliance = @precise"), &constants, &registry, Context::NumericOnly).unwrap();
    assert_eq!(parsed.rows.raw(id(&registry, "starting_compliance")), Some(499_999));
    for text in ["starting_compliance = @missing", "starting_compliance = missing", "starting_compliance = 92233720368548"] {
        assert!(Source::parse(&script(text), &constants, &registry, Context::NumericOnly).is_err(), "{text}");
    }
    let reconstructed =
        Script { items: vec![ScriptItem { key: Some("starting_compliance".into()), op: Op::Eq, value: ScriptValue::Scalar("5".into()) }] };
    assert!(Source::parse(&reconstructed, &constants, &registry, Context::NumericOnly).is_err());
    let ignored = source("fascism_drift = 1 synthetic_unregistered = arbitrary none = 10", &registry);
    assert_eq!(ignored.ignored_names, ["fascism_drift", "synthetic_unregistered", "none"]);
    assert_eq!(ignored.rows, Rows::default());
}

#[test]
fn merge_overflow_reports_incomplete_prefix_instead_of_rollback_or_successful_zero() {
    let registry = Registry::default();
    let source = source("air_detection = 0.1 starting_compliance = 92233720368547.75807", &registry);
    let mut destination = Rows::default();
    assert!(destination.merge_scaled(&source, SCALE).is_err());
    assert_eq!(destination.raw(id(&registry, "air_detection")), Some(10_000));
    assert_eq!(
        destination.raw(id(&registry, "starting_compliance")),
        Some(0),
        "the failing row was inserted before the unsupported multiply"
    );
    let mut sum = Rows::default();
    sum.set_source_raw(id(&registry, "air_detection"), i64::MAX).unwrap();
    assert!(sum.merge_scaled(&source, SCALE).is_err());
    assert_eq!(sum.raw(id(&registry, "air_detection")), Some(i64::MAX));
}
