use super::CountryMods;
use super::compute;
use crate::ideas_data::IdeaDef;
use aoww_data::doctrines::DoctrineData;
use aoww_data::ideas_data::IdeaData;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_czech_powerhouse_modifier_keys_are_read() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let ideas = crate::ideas_data::load(&dir.join("common/ideas"));
    let native = &ideas.ideas["CZE_powerhouse_of_europe_idea"].modifiers;
    assert_eq!(native["industrial_capacity_factory_powered"], 0.10);
    assert_eq!(native["industrial_capacity_dockyard_powered"], 0.10);
    let m = compute(&ideas, &DoctrineData::default(), &["CZE_powerhouse_of_europe_idea".into()], &[]);
    assert_eq!((m.factory_powered_output, m.dockyard_powered_output), (0.10, 0.10));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_closed_economy_has_zero_exports() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let ideas = crate::ideas_data::load(&dir.join("common/ideas"));
    assert_eq!(ideas.ideas["closed_economy"].modifiers["min_export"], 0.0);
    let m = compute(&ideas, &DoctrineData::default(), &["closed_economy".into()], &[]);
    assert_eq!(m.min_export_share(0.25), 0.0);
}

#[test]
fn sums_known_keys_and_ignores_others() {
    let mut ideas = IdeaData::default();
    let def = |kv: &[(&str, f32)]| IdeaDef { modifiers: kv.iter().map(|&(k, v)| (k.to_owned(), v)).collect(), ..Default::default() };
    ideas.ideas.insert(
        "a".into(),
        def(&[
            ("stability_factor", 0.1),
            ("army_attack_factor", 0.05),
            ("experience_gain_army", 0.3),
            ("experience_gain_army_factor", 0.25),
            ("autonomy_gain_trade_factor", -0.2),
            ("autonomy_gain_global_factor", 0.1),
            ("unknown_key", 9.0),
        ]),
    );
    ideas.ideas.insert("b".into(), def(&[("stability_factor", -0.02), ("consumer_goods_expected_value", 0.25)]));
    let m = compute(&ideas, &DoctrineData::default(), &["a".into(), "b".into(), "missing".into()], &[]);
    assert!((m.stability - 0.08).abs() < 1e-6);
    assert!((m.army_attack - 0.05).abs() < 1e-6);
    assert!((m.army_experience_daily - 0.3).abs() < 1e-6);
    assert!((m.army_experience_factor - 0.25).abs() < 1e-6);
    assert!((m.autonomy_gain_trade_factor + 0.2).abs() < 1e-6);
    assert!((m.autonomy_gain_global_factor - 0.1).abs() < 1e-6);
    assert_eq!((m.consumer_goods_fraction(300) * 1000.0) as i64, 250);
    assert_eq!((CountryMods::default().consumer_goods_fraction(300) * 1000.0) as i64, 300);
}
