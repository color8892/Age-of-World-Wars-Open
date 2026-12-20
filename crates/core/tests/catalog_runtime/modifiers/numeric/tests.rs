use super::{Context, Lookup, Registry, Source};
fn id(registry: &Registry, key: &str) -> u32 {
    let Lookup::Registered(descriptor) = registry.lookup(key) else { panic!("registered key {key}") };
    descriptor.id
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn installed_targeted_idea_and_trait_payloads_decode_all_their_fixed_numeric_rows() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let registry = Registry::default();
    let ideas = crate::ideas_data::load(&dir.join("common/ideas"));
    let idea = &ideas.ideas["CZE_trade_agreement_HUN"].targeted_modifiers[0];
    let parsed = Source::parse(&idea.block, &idea.constants, &registry, Context::Targeted).unwrap();
    assert_eq!(parsed.rows.raw(id(&registry, "extra_trade_to_target_factor")), Some(35_000));
    assert_eq!(parsed.rows.raw(id(&registry, "trade_cost_for_target_factor")), Some(-35_000));
    let (_, traits) = crate::characters::load(&dir, &Default::default());
    let source = &traits.targeted_modifiers["austrian_exile"][0];
    let parsed = Source::parse(&source.block, &source.constants, &registry, Context::Targeted).unwrap();
    assert_eq!(parsed.rows.raw(id(&registry, "attack_bonus_against")), Some(10_000));
    assert_eq!(parsed.rows.raw(id(&registry, "defense_bonus_against")), Some(10_000));
}
