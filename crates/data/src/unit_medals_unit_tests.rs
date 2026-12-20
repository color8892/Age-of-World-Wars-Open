use super::{UnitMedal, division_bonus, load};

fn medal(attack: f32, defence: f32, breakthrough: f32, strength: f32) -> UnitMedal {
    UnitMedal { attack, defence, breakthrough, strength, ..UnitMedal::default() }
}

struct TempDir(std::path::PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn division_bonus_sums_only_the_requested_division_and_scales() {
    let defs = [medal(0.1, 0.0, 0.0, 0.0), medal(0.0, 0.2, 0.3, 0.4)];
    let awarded = [(1, 0), (2, 0), (2, 1), (3, 1)];
    let bonus = division_bonus(&awarded, &defs, 2, 0.0);
    assert!((bonus[0] - 0.1).abs() < 1e-6);
    assert!((bonus[1] - 0.2).abs() < 1e-6);
    assert!((bonus[2] - 0.3).abs() < 1e-6);
    assert!((bonus[3] - 0.4).abs() < 1e-6);
    let doubled = division_bonus(&awarded, &defs, 2, 1.0);
    assert!((doubled[1] - 0.4).abs() < 1e-6);
}

#[test]
fn division_bonus_ignores_unknown_medals_and_clamps_negative_scale() {
    let defs = [medal(0.1, 0.1, 0.1, 0.1)];
    assert_eq!(division_bonus(&[(5, 9)], &defs, 5, 0.0), [0.0; 4]);
    assert_eq!(division_bonus(&[(5, 0)], &defs, 4, 0.0), [0.0; 4]);
    assert_eq!(division_bonus(&[(5, 0)], &defs, 5, -3.0), [0.0; 4]);
    assert_eq!(division_bonus(&[], &defs, 1, 0.5), [0.0; 4]);
}

#[test]
fn load_resolves_tags_through_nested_triggers_and_survives_cycles() {
    let dir = TempDir(std::env::temp_dir().join(format!("aoww-unit-medals-{}", std::process::id())));
    let triggers = dir.0.join("common/scripted_triggers");
    let medals = dir.0.join("common/unit_medals");
    std::fs::create_dir_all(&triggers).unwrap();
    std::fs::create_dir_all(&medals).unwrap();
    std::fs::write(
        triggers.join("t.txt"),
        "should_have_a_medals_trigger = { original_tag = AAA should_have_b_medals_trigger = yes }\n\
             should_have_b_medals_trigger = { original_tag = BBB should_have_a_medals_trigger = yes }\n",
    )
    .unwrap();
    std::fs::write(
        medals.join("m.txt"),
        "unit_medals = {\n\
               first = { cost = 45 officer_xp = 10 available = { should_have_a_medals_trigger = yes } \
                 unit_modifiers = { army_attack_factor = 0.05 breakthrough_factor = 0.1 } }\n\
               second = { }\n\
             }\n",
    )
    .unwrap();
    let data = load(&dir.0).unwrap();
    assert_eq!(data.medals.len(), 2);
    let first = &data.medals[0];
    assert_eq!((first.id.as_str(), first.cost, first.officer_xp), ("first", 45, 10));
    assert_eq!(first.tags, ["AAA", "BBB"]);
    assert!((first.attack - 0.05).abs() < 1e-6 && (first.breakthrough - 0.1).abs() < 1e-6);
    let second = &data.medals[1];
    assert_eq!((second.cost, second.tags.len()), (30, 0));
}

#[test]
fn load_of_missing_directories_is_empty() {
    let missing = std::env::temp_dir().join("aoww-unit-medals-does-not-exist");
    assert!(load(&missing).unwrap().medals.is_empty());
}
