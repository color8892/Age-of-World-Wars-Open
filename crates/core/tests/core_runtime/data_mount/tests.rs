use aoww_core::data_mount::{inventory, names};
use aoww_core::pdx;
use std::path::PathBuf;

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("aoww-dlc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn builtin_names_register_dlcs_without_content() {
    let game = Fixture::new("builtin");
    std::fs::write(game.0.join("builtin_dlc.txt"), "# merged\nNo Step Back\nLa Resistance\n\n  No Step Back  # duplicate\n").unwrap();
    let packs = inventory(&game.0).unwrap();
    assert_eq!(packs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["La Resistance", "No Step Back"]);
    assert!(packs.iter().all(|p| p.descriptor == game.0.join("builtin_dlc.txt")));
    assert_eq!(names(&game.0).unwrap().len(), 2, "merged DLCs are enabled, so has_dlc holds");
}

#[test]
fn data_without_a_name_list_has_no_dlcs() {
    let game = Fixture::new("none");
    assert!(inventory(&game.0).unwrap().is_empty());
}

#[test]
fn leftover_dlc_folders_are_refused_instead_of_silently_ignored() {
    for folder in ["dlc", "integrated_dlc"] {
        let game = Fixture::new(folder);
        std::fs::create_dir_all(game.0.join(folder).join("pack")).unwrap();
        let error = inventory(&game.0).unwrap_err();
        assert!(error.contains(folder) && error.contains("merge_dlc_into_base"), "{error}");
    }
}

#[test]
fn builtin_names_reach_the_world_has_dlc_trigger_and_history_branches() {
    let game = Fixture::new("gate");
    std::fs::write(game.0.join("builtin_dlc.txt"), "Gotterdammerung\nNo Step Back\n").unwrap();
    let enabled = names(&game.0).unwrap();
    let (mut world, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    std::sync::Arc::get_mut(&mut world.st).expect("fixture has sole static owner").installed_dlcs = enabled.clone();
    let (parsed, _) = pdx::parse("has_dlc = \"Gotterdammerung\"");
    assert_eq!(aoww_core::script::conditions::trigger(&world, &pdx::Script::from_block(&parsed, &Default::default()), 0), Some(true));
    let (parsed, _) = pdx::parse("has_dlc = \"Man the Guns\"");
    assert_eq!(aoww_core::script::conditions::trigger(&world, &pdx::Script::from_block(&parsed, &Default::default()), 0), Some(false));
    let (history, _) = pdx::parse("if = { limit = { has_dlc = \"No Step Back\" } set_air_oob = modular } else = { set_air_oob = fixed }");
    assert_eq!(aoww_core::game_data::initial_history_value(&history, &enabled, (1936, 1, 1), "set_air_oob").as_deref(), Some("modular"));
    let mut without = enabled;
    without.remove("No Step Back");
    assert_eq!(aoww_core::game_data::initial_history_value(&history, &without, (1936, 1, 1), "set_air_oob").as_deref(), Some("fixed"));
}
