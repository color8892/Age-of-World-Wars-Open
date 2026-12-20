use aoww_core::tech::load;

#[test]
fn parses_technologies_and_dependencies() {
    let game_dir = aoww_core::testkit::game_dir().expect("native technology definitions required");
    let data = load(&game_dir).unwrap();
    assert!(data.techs.len() > 400, "Should load over 400 technologies, found {}", data.techs.len());

    let inf1 = data.index("infantry_weapons1");
    assert!(inf1.is_some(), "infantry_weapons1 should exist");
    let inf1_idx = inf1.unwrap();
    let inf1_tech = data.get(inf1_idx).unwrap();
    assert_eq!(inf1_tech.start_year, 1936);

    let inf0 = data.index("infantry_weapons");
    if let Some(inf0_idx) = inf0 {
        assert!(inf1_tech.prerequisites.contains(&inf0_idx), "infantry_weapons1 should require infantry_weapons");
    }

    let conc = data.index("concentrated_industry");
    let disp = data.index("dispersed_industry");
    if let (Some(c), Some(d)) = (conc, disp) {
        let c_tech = data.get(c).unwrap();
        let d_tech = data.get(d).unwrap();
        assert!(c_tech.xor.contains(&d) || d_tech.xor.contains(&c), "Industry doctrines should be XOR");
    }

    if let Some(inf2_idx) = data.index("infantry_weapons2") {
        let inf2 = data.get(inf2_idx).unwrap();
        assert!(inf2.sub_unit_modifiers.contains_key("category_light_infantry"), "infantry_weapons2 should modify category_light_infantry");
        let m = &inf2.sub_unit_modifiers["category_light_infantry"];
        assert!((m.soft_attack - 0.05).abs() < 1e-4, "infantry_weapons2 soft attack should be +0.05, got {}", m.soft_attack);
    }
}

#[test]
fn tech_allow_real_data_loads_non_empty_allow() {
    let game_dir = aoww_core::testkit::game_dir().expect("native technology definitions required");
    let data = load(&game_dir).unwrap();
    let has_non_empty_allow = data.techs.iter().any(|t| t.allow.as_ref().is_some_and(|s| !s.items.is_empty()));
    assert!(has_non_empty_allow, "At least one technology in real data should have non-empty allow");
}
