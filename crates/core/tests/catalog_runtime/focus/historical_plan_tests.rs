use super::load_historical_plans;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn reads_vanilla_historical_focus_order() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let plans = load_historical_plans(&dir);
    let german = &plans["GER"];
    assert!(german.iter().position(|id| id == "GER_anschluss").unwrap() < german.iter().position(|id| id == "GER_danzig_or_war").unwrap());
    assert!(plans["JAP"].iter().any(|id| id == "JAP_reinforce_the_beijing_garrison"));
}

/// Shared focuses live at a file's top level and trees pull them in by
/// name; without that, a whole shared branch is invisible and the
/// prerequisites that point into it silently weaken.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn shared_focus_definitions_land_in_the_trees_that_pull_them_in() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let data = super::load(&dir);
    // Brazil's tree references SMB_army / SMB_air_force / SMB_navy, which
    // are defined in the shared military branch file.
    let bra = data.trees.iter().find(|t| t.id == "brazil_tree").expect("Brazil's tree");
    let ids: Vec<&str> = bra.focuses.iter().map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&"SMB_army"), "the shared army branch is part of the tree");
    assert!(ids.contains(&"SMB_navy"), "so is the naval one");
    // The shared blocks are real focuses, not stubs: each keeps the
    // position from its own definition.
    let army = bra.focuses.iter().find(|f| f.id == "SMB_army").unwrap();
    let navy = bra.focuses.iter().find(|f| f.id == "SMB_navy").unwrap();
    assert!((army.x, army.y) != (navy.x, navy.y), "shared focuses keep their own grid positions");
    assert!(!army.icon.contains("unknown"), "so does the icon, including the tag-conditional block form: {}", army.icon);
    // Every tree's prerequisites point at real focuses in that tree.
    for t in &data.trees {
        for f in &t.focuses {
            for &p in f.prerequisites.iter().flatten() {
                assert!((p as usize) < t.focuses.len(), "tree {} focus {}: prerequisite index {p} out of range", t.id, f.id);
            }
        }
    }
}

/// `joint_focus` blocks are the same shape as shared ones but shared by
/// several countries' trees (GoE Saadabad branch, ABDA, Habsburg);
/// without them 16 vanilla trees lose the branches they point into.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn joint_focus_definitions_land_in_the_trees_that_pull_them_in() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let data = super::load(&dir);
    for (tree, joints) in [
        ("afghanistan_tree", &["SSB_the_saadabad_pact", "SSB_economic_cooperation"][..]),
        ("australia_taog_focus", &["ABDA_abdacom", "ABDA_fortress_singapore"][..]),
        ("austria_focus_tree", &["HABSBURG_part_of_something_bigger"][..]),
    ] {
        let t = data.trees.iter().find(|t| t.id == tree).unwrap_or_else(|| panic!("tree {tree}"));
        for joint in joints {
            let f = t.focuses.iter().find(|f| &f.id == joint).unwrap_or_else(|| panic!("tree {tree}: joint focus {joint} is missing"));
            assert!(!f.icon.contains("unknown"), "tree {tree}: joint focus {joint} keeps its icon: {}", f.icon);
            // The branch's prerequisites must point at focuses that are in
            // the tree, not silently weaken to an empty group.
            for &p in f.prerequisites.iter().flatten() {
                assert!((p as usize) < t.focuses.len(), "tree {tree}: prerequisite index {p} out of range");
            }
        }
    }
}

/// Referencing a shared root pulls in the branch under it: the Trial of
/// Allegiance military branch defines 76 focuses while every tree
/// references only its three roots, and Brazil's own script triggers on
/// `has_completed_focus = SMB_motorized`, which is never referenced.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn shared_roots_pull_in_their_downstream_branch() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let data = super::load(&dir);
    let bra = data.trees.iter().find(|t| t.id == "brazil_tree").expect("Brazil's tree");
    assert!(bra.focuses.iter().any(|f| f.id == "SMB_motorized"), "a downstream military-branch focus is part of the tree");
    assert!(bra.focuses.iter().any(|f| f.id == "SMB_department_of_propaganda"), "so is a second one");
}
