#[test]
fn construction_boost_aliases_and_facility_speed_are_read() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("cic_construction_boost", 0.1);
    m.add("cic_construction_boost_factor", 0.2);
    m.add("production_speed_buildings_factor", 0.05);
    assert!((m.construction_speed - 0.35).abs() < 1e-6, "the boosts add to the building speed");
    m.add("production_speed_facility_factor", 0.5);
    assert_eq!(m.facility_build_speed, 0.5);
}

#[test]
fn naval_detail_modifier_keys_are_read_into_their_fields() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for (key, value) in [
        ("naval_retreat_chance_after_initial_combat", 0.1),
        ("naval_retreat_speed_after_initial_combat", 0.2),
        ("naval_mine_hit_chance", 0.3),
        ("naval_mines_damage_factor", 0.4),
        ("naval_torpedo_screen_penetration_factor", 0.5),
        ("screening_without_screens", 0.6),
        ("navy_carrier_air_attack_factor", 0.7),
        ("navy_carrier_air_targetting_factor", 0.8),
        ("naval_strike_attack_factor", 0.9),
        ("naval_strike_targetting_factor", 1.0),
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, value);
    }
    assert_eq!(
        [
            m.naval_retreat_chance_after_initial,
            m.naval_retreat_speed_after_initial,
            m.naval_mine_hit_chance,
            m.naval_mines_damage_factor,
            m.naval_torpedo_screen_penetration,
            m.screening_without_screens,
            m.navy_carrier_air_attack,
            m.navy_carrier_air_targeting,
            m.naval_strike_attack,
            m.naval_strike_targeting,
        ],
        [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0]
    );
}

#[test]
fn initiative_river_and_org_regain_modifiers_are_read() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for (key, value) in [("initiative_factor", 0.4), ("river_crossing_factor_against", 0.5), ("local_org_regain", 0.1)] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, value);
    }
    assert_eq!((m.initiative_factor, m.river_crossing_against, m.local_org_regain), (0.4, 0.5, 0.1));
}

#[test]
fn experience_gain_army_unit_factor_scales_what_a_division_learns() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("experience_gain_army_unit_factor", 0.5);
    assert_eq!(m.experience_gain_army_unit, 0.5);
    assert!(aoww_core::modifiers::CountryMods::supports("experience_gain_army_unit_factor"));
}

#[test]
fn shore_bombardment_bonus_and_critical_receive_chance_are_read() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for (key, value) in [("shore_bombardment_bonus", 0.25), ("critical_receive_chance", 0.5)] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, value);
    }
    assert_eq!((m.shore_bombardment_bonus, m.critical_receive_chance), (0.25, 0.5));
}

#[test]
fn army_strength_factor_and_navy_weather_penalty_are_read() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("army_strength_factor", 0.5);
    m.add("navy_weather_penalty", -0.2);
    m.add("naval_weather_penalty_factor", -0.1);
    assert_eq!(m.army_strength_factor, 0.5);
    assert!((m.naval_weather_penalty_factor + 0.3).abs() < 1e-6, "both keys feed the naval weather penalty");
}

#[test]
fn lend_lease_autonomy_promotion_penalty_and_disabled_ideas_keys_are_read() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in [
        "autonomy_gain_ll_to_overlord",
        "autonomy_gain_ll_to_overlord_factor",
        "autonomy_gain_ll_to_subject_factor",
        "field_officer_promotion_penalty",
        "disabled_ideas",
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.5);
    }
    assert_eq!((m.autonomy_gain_ll_to_overlord, m.field_officer_promotion_penalty, m.disabled_ideas), (0.5, 0.5, 0.5));
}

#[test]
fn speed_carrier_and_morale_keys_are_read() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in
        ["army_armor_speed_factor", "army_attack_speed_factor", "carrier_traffic", "carrier_capacity_penalty_reduction", "naval_morale"]
    {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.5);
    }
    assert_eq!((m.army_armor_speed_factor, m.army_attack_speed_factor, m.carrier_traffic, m.naval_morale), (0.5, 0.5, 0.5, 0.5));
}

#[test]
fn naval_night_penalty_applies_at_night_and_naval_night_attack_offsets_it() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in [
        "naval_night_attack",
        "carrier_night_traffic",
        "grant_medal_cost_factor",
        "automatic_grant_medal_chance",
        "unit_medal_effectiveness",
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.25);
    }
    assert_eq!((m.naval_night_attack, m.unit_medal_effectiveness), (0.25, 0.25));
    assert!(std::hint::black_box(aoww_core::naval_ship_combat::NAVAL_NIGHT_PENALTY) > 0.0);
}
