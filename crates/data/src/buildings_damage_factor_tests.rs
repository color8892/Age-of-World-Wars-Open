use super::*;

#[test]
fn building_damage_factor_distinguishes_absent_zero_positive_and_duplicate_script_values() {
    let dir = std::env::temp_dir().join(format!("aoww-building-factor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("00_factors.txt"), "buildings = { absent = { } immune = { damage_factor = 0 } reduced = { damage_factor = 0.5 } dam_like = { damage_factor = 0 damage_factor = -1 } }").unwrap();
    let data = load(&dir).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let factor = |key: &str| &data.defs[key].damage_factor;
    assert_eq!(factor("absent"), &BuildingDamageFactor::Unspecified);
    assert_eq!(factor("immune"), &BuildingDamageFactor::Explicit(0.0));
    assert_eq!(factor("reduced"), &BuildingDamageFactor::Explicit(0.5));
    assert_eq!(factor("dam_like"), &BuildingDamageFactor::Ambiguous(vec![0.0, -1.0]));
    assert_eq!(data.defs["dam_like"].source_file.as_deref(), Some("00_factors.txt"));
    assert!(factor("absent").permits_regular_strategic_bombing());
    assert!(factor("reduced").permits_regular_strategic_bombing());
    assert!(!factor("immune").permits_regular_strategic_bombing());
    assert!(!factor("dam_like").permits_regular_strategic_bombing());
}
