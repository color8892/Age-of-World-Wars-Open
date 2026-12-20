use crate::sim::CountryId;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::sim::test_runtime::initialize_focus_selection;
use aoww_sim_politics::national_politics::load_focus_tree;
use std::sync::Arc;

fn weighted_world() -> World {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let path = std::env::temp_dir().join(format!("aoww-focus-selection-{}", std::process::id()));
    let dir = path.join("common/national_focus");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("selection.txt"),
        r#"
        focus_tree={id=fallback default=yes focus={id=generic}}
        focus_tree={id=permitted country={factor=0 modifier={add=10 has_country_flag=tree_permit}} focus={id=actual}}
        focus_tree={id=explicit country={factor=0} focus={id=override}}
    "#,
    )
    .unwrap();
    let catalog = crate::focus::load(&path);
    std::fs::remove_file(dir.join("selection.txt")).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    std::fs::remove_dir(path.join("common")).unwrap();
    std::fs::remove_dir(&path).unwrap();
    Arc::make_mut(&mut w.st).focus = Arc::new(catalog);
    w.script_vars.flags[0].insert("tree_permit".into());
    initialize_focus_selection(&mut w);
    w
}

#[test]
fn initial_country_state_defaults_and_saved_override_are_distinct() {
    let mut w = weighted_world();
    let chosen = w.focus.tree[0].unwrap();
    assert_eq!(w.st.focus.trees[chosen].id, "permitted");
    assert_eq!(w.st.focus_tree[0], Some(chosen));
    assert!(w.focus.tree_override[0].is_none());
    assert!(aoww_core::sim::national_politics::focus_selection_error(&w, CountryId(0)).is_none());
    load_focus_tree(&mut w, CountryId(0), "explicit", false, None).unwrap();
    assert_eq!(w.focus.tree_override[0].as_deref(), Some("explicit"));
    let path = crate::testkit::TempSave::new("focus-selection-override");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let bytes = crate::save::read(&path).unwrap();
    let mut reopened = w.clone();
    crate::testkit::load_complete(&mut reopened, bytes).unwrap();
    assert_eq!(reopened.focus.tree, w.focus.tree);
    assert_eq!(reopened.focus.tree_override, w.focus.tree_override);
    assert_eq!(crate::testkit::world_bytes(&reopened), crate::testkit::world_bytes(&w));
}

#[test]
fn unresolved_initial_selection_returns_a_reason_before_advancing() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.focus.tree[0] = None;
    Arc::make_mut(&mut w.st).focus_selection_errors[0] = Some("unsupported country modifier".into());
    let before = crate::testkit::world_bytes(&w);
    assert_eq!(crate::sim::world_day::try_step_day(&mut w).err().as_deref(), Some("unsupported country modifier"));
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[cfg(feature = "real-data-tests")]
#[test]
fn installed_native_country_weights_resolve_and_raj_uses_goe() {
    let (w, data) = crate::testkit::real_world(WarMode::None).expect("full installed native data required");
    assert!(w.st.installed_dlcs.contains("Graveyard of Empires"));
    let errors = w.st.focus_selection_errors.iter().flatten().collect::<Vec<_>>();
    assert!(errors.is_empty(), "native country selection must resolve without guessed conditions: {errors:?}");
    let raj = data.tag("RAJ").unwrap() as usize;
    let tree = w.focus.tree[raj].unwrap();
    assert_eq!(w.st.focus.trees[tree].id, "indian_focus_goe");
    assert_eq!(w.st.focus_tree[raj], Some(tree));
    assert!(w.st.focus.trees[tree].focuses.iter().any(|f| f.id == "RAJ_quinine"));
}
