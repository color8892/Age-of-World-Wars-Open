use super::load;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn v138_defines_and_naval_spirits_read_real_sources() {
    let dir = crate::testkit::game_dir().expect("installed data is required");
    let d = load(&dir.join("common/defines")).unwrap();
    assert_eq!((d.mastery_min_daily, d.mastery_bank_rate, d.mastery_bank_max, d.mastery_hq_per_skill), (0.0, 0.25, 200.0, 0.01));
    assert_eq!(d.naval_mission_mastery_factors, vec![0.0, 0.2, 0.05, 0.3, 0.2, 0.2, 0.2, 0.0, 0.0, 0.0]);
    assert_eq!((d.aircraft_thrust_weight_agility_factor, d.aircraft_single_naval_armament_category), (0.5, true));
    assert_eq!((d.naval_upgrade_base_xp, d.naval_upgrade_ramp_xp), (2500, 500));
    assert_eq!((d.naval_refit_resource_min, d.naval_refit_damage_progress), (0.2, 0.5));
    let ideas = crate::ideas_data::load(&dir.join("common/ideas"));
    let spirit = ideas
        .ideas
        .values()
        .find(|idea| idea.modifiers.get("refit_speed") == Some(&0.25) && idea.modifiers.get("repair_speed_factor") == Some(&0.15))
        .expect("installed naval spirit supplies both modifiers");
    let mut mods = crate::modifiers::CountryMods::default();
    for (key, value) in &spirit.modifiers {
        mods.add(key, *value);
    }
    assert_eq!((mods.ship_refit_speed_factor, mods.ship_repair_speed_factor), (0.25, 0.15));
}
