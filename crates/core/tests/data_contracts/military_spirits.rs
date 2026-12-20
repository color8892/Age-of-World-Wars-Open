use aoww_core::ideas_data::{load, load_category_source};

#[test]
fn category_metadata_retains_cost_slot_and_missing_fields() {
    let dir = std::env::temp_dir().join(format!("aoww_spirit_source_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("tags.txt");
    std::fs::write(&file, "idea_categories={ naval_command_spirit={ type=navy_spirit cost=50 removal_cost=-1 slot=naval_command_spirit } incomplete={ type=air_spirit cost=1.5 } }").unwrap();
    let rows = load_category_source(&dir);
    let navy = &rows["naval_command_spirit"];
    assert_eq!(navy.kind.as_deref(), Some("navy_spirit"));
    assert_eq!(navy.slots, ["naval_command_spirit"]);
    assert_eq!((navy.cost, navy.removal_cost), (Some(50), Some(-1)));
    assert_eq!((rows["incomplete"].cost, rows["incomplete"].removal_cost), (None, None));
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
#[cfg(feature = "real-data-tests")]
#[test]
fn native_nine_spirit_category_metadata_and_night_idea() {
    let root = aoww_core::testkit::game_dir().expect("native data required");
    let data = load(&root.join("common/ideas"));
    for (name, kind, cost) in [
        ("academy_spirit", "army_spirit", 20),
        ("army_spirit", "army_spirit", 35),
        ("division_command_spirit", "army_spirit", 50),
        ("naval_academy_spirit", "navy_spirit", 20),
        ("navy_spirit", "navy_spirit", 35),
        ("naval_command_spirit", "navy_spirit", 50),
        ("air_force_academy_spirit", "air_spirit", 50),
        ("air_force_spirit", "air_spirit", 50),
        ("air_force_command_spirit", "air_spirit", 50),
    ] {
        let row = data.categories.get(name).expect("required native category");
        assert_eq!(row.kind.as_deref(), Some(kind));
        assert_eq!(row.slots.as_slice(), [name]);
        assert_eq!((row.cost, row.removal_cost), (Some(cost), Some(-1)));
    }
    let night = data.ideas.get("night_fighting_spirit").expect("native night spirit");
    assert_eq!(night.category, "naval_command_spirit");
    assert!(night.available.is_some());
    assert_eq!(night.modifiers.get("night_spotting_chance"), Some(&0.1));
    assert!(data.ideas.values().any(|idea| idea.visible.is_some()), "native visibility must be retained");
}

#[test]
fn selector_gate_scalar_and_duplicate_never_become_unrestricted() {
    let root = std::env::temp_dir().join(format!("aoww_spirit_gate_{}", std::process::id()));
    let dir = root.join("ideas");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("gates.txt"),"ideas={ naval_command_spirit={ malformed={ ledger=navy available=bad } duplicated={ ledger=navy visible={ always=yes } visible={ always=no } } clean={ ledger=navy available={ always=yes } } } }").unwrap();
    let data = load(&dir);
    assert!(data.ideas["malformed"].spirit_condition_invalid);
    assert!(data.ideas["duplicated"].spirit_condition_invalid);
    assert!(!data.ideas["clean"].spirit_condition_invalid);
    std::fs::remove_file(dir.join("gates.txt")).unwrap();
    std::fs::remove_dir(dir).unwrap();
    std::fs::remove_dir(root).unwrap();
}
