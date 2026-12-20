#[test]
fn vanilla_special_projects_load() {
    let dir = aoww_core::default_game_dir();
    let dlcs = aoww_core::data_mount::names(&dir).unwrap();
    let mut tech = aoww_core::tech::load(&dir).unwrap();
    let before = tech.techs.len();
    let sp = aoww_core::special_projects::load(&dir, &dlcs, &mut tech).unwrap();
    assert_eq!(sp.specializations.len(), 4, "{:?}", sp.specializations);
    assert!(sp.projects.len() >= 40, "{}", sp.projects.len());
    assert!(sp.facilities.len() >= 4);
    assert_eq!(sp.constants.get("sp_time.prototype.short"), Some(&45.0));
    assert_eq!(sp.ranges.get("sp_complexity.small"), Some(&(15.0, 25.0)));
    let p = &sp.projects[sp.project("sp:sp_land_flamethrower_tank").unwrap() as usize];
    assert_eq!((p.prototype_time, p.complexity), (45, (15.0, 25.0)));
    assert!(!p.rewards.is_empty());
    assert!(tech.techs.len() > before, "project unlocks become hidden technologies");
    let t = &tech.techs[p.output.tech.unwrap() as usize];
    assert!(t.enables_subunits.iter().any(|s| s == "light_flame_tank"), "{:?}", t.enables_subunits);
    assert!(sp.tech_specializations.iter().any(|&m| m != 0));
    assert!(sp.traits.iter().any(|t| t.id == "scientist_trait_genius" && t.special_project_speed_factor > 0.0));
    let reactor = &sp.projects[sp.project("sp:sp_nuclear_reactor").unwrap() as usize];
    assert_eq!(reactor.resources, vec![(aoww_types::res::TUNGSTEN, 3.0), (aoww_types::res::STEEL, 6.0), (aoww_types::res::CHROMIUM, 6.0)]);
    assert!(reactor.tags.iter().any(|tag| tag == "sp_tag_nuclear_power"));
    assert!(sp.projects.iter().all(|p| p.resources.windows(2).all(|pair| pair[0].0 < pair[1].0)
        && p.resources.iter().all(|&(resource, amount)| resource < aoww_types::res::N && amount.is_finite() && amount >= 0.0)));
}

#[test]
fn native_cruiser_submarine_unlock_selects_only_the_installed_dlc_hull() {
    let dir = aoww_core::default_game_dir();
    let installed = aoww_core::data_mount::names(&dir).unwrap();
    let load_hulls = |mtg: bool| {
        let mut dlcs = installed.clone();
        if mtg {
            dlcs.insert("Man the Guns".to_owned());
        } else {
            dlcs.remove("Man the Guns");
        }
        let mut tech = aoww_core::tech::load(&dir).unwrap();
        let sp = aoww_core::special_projects::load(&dir, &dlcs, &mut tech).unwrap();
        let project = &sp.projects[sp.project("sp:sp_naval_cruiser_submarine").expect("native cruiser submarine project") as usize];
        let output_tech = &tech.techs[project.output.tech.expect("native equipment unlock tech") as usize];
        output_tech.enables.clone()
    };

    let legacy = load_hulls(false);
    assert!(legacy.iter().any(|hull| hull == "cruiser_submarine"), "legacy hull should be admitted: {legacy:?}");
    assert!(!legacy.iter().any(|hull| hull == "ship_hull_cruiser_submarine"), "MTG hull must not leak into legacy: {legacy:?}");
    let mtg = load_hulls(true);
    assert!(mtg.iter().any(|hull| hull == "ship_hull_cruiser_submarine"), "MTG hull should be admitted: {mtg:?}");
    assert!(!mtg.iter().any(|hull| hull == "cruiser_submarine"), "legacy hull must not leak into MTG: {mtg:?}");
}
