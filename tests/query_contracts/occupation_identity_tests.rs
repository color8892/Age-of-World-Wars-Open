use crate::query::government::{first_occupier, occupation_panel};
use aoww_core::sim::{WarMode, World};
use std::sync::Arc;

const LAWS: &str = r#"
    baseline = { default_law = yes gui_order = 10 }
    legal_owner_law = { gui_order = 20 }
    history_owner_law = { gui_order = 30 }
    selected_target_law = { gui_order = 40 }
"#;

struct TempDirectory(std::path::PathBuf);
impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> (World, u16, u16, u16, u16, usize) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = TempDirectory(std::env::temp_dir().join(format!(
        "aoww-occupation-query-identity-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )));
    std::fs::create_dir_all(&dir.0).unwrap();
    std::fs::write(dir.0.join("laws.txt"), LAWS).unwrap();
    let laws = aoww_core::occupation_laws::load(&dir.0);
    let data = aoww_core::testkit::grid_data(3, 3, &["GER", "POL", "ITA", "FRA"], 0, 0);
    let mut world = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(3, 3, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut world.st).occupation_laws = Arc::new(laws);

    let player = data.tag("GER").unwrap();
    let legal_owner = data.tag("POL").unwrap();
    let historical_owner = data.tag("ITA").unwrap();
    let selected_target = data.tag("FRA").unwrap();
    let state = 0;
    let capital = world.st.states[state].capital;
    world.state_owner[state] = aoww_types::CountryId(legal_owner);
    Arc::make_mut(&mut world.st).orig_owner[capital as usize] = aoww_types::CountryId(historical_owner);
    for &province in &world.st.states[state].provinces {
        world.controller[province as usize] = aoww_types::CountryId(player);
    }
    world.occupation.resistance_country = vec![(state as u32, historical_owner)];
    world.occupation.occupation_runtime.states[state].selected = Some(selected_target);

    let law_index = |id: &str| world.st.occupation_laws.laws.iter().position(|law| law.id == id).unwrap() as u32;
    let baseline = law_index("baseline") as u16;
    let legal_law = law_index("legal_owner_law");
    let history_law = law_index("history_owner_law");
    let selected_law = law_index("selected_target_law");
    world.occupation.default_occupation_law[player as usize] = baseline;
    world.occupation.occupation_policies =
        vec![(player, legal_owner, legal_law), (player, historical_owner, history_law), (player, selected_target, selected_law)];
    (world, player, legal_owner, historical_owner, selected_target, state)
}

#[test]
fn occupation_queries_use_selected_resisting_country_not_legal_or_history_owner() {
    let (world, player, legal_owner, historical_owner, selected_target, state) = fixture();
    let capital = world.st.states[state].capital;
    assert_eq!(world.state_owner[state], legal_owner);
    assert_eq!(world.st.orig_owner[capital as usize], historical_owner);
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&world, state), selected_target);

    let panel = occupation_panel(&world, &crate::query::take_snapshot(&aoww::query::RULES, &world), player);
    assert_eq!(panel.entries.len(), 1);
    let entry = &panel.entries[0];
    assert_eq!(entry.appearance.country, selected_target);
    assert_eq!(entry.states.iter().map(|s| s.id).collect::<Vec<_>>(), vec![world.st.states[state].id]);
    assert_eq!(entry.law_key, "selected_target_law");
    assert_eq!(first_occupier(&world, &crate::query::take_snapshot(&aoww::query::RULES, &world)), Some(player));

    let details = crate::query::state_details::state_live_details(&aoww::query::RULES, &world, player, capital).unwrap();
    let occupation = details.occupation.unwrap();
    assert_eq!(occupation.country, selected_target);
    assert_eq!(occupation.law_key, "selected_target_law");

    let options = crate::query::state_details::occupation_options(&aoww::query::RULES, &world, player, Some(selected_target)).unwrap();
    assert_eq!(options.target_tag.as_deref(), Some("FRA"));
    assert!(options.laws.iter().any(|law| law.selected && law.name_key == "selected_target_law"));
    assert!(crate::query::state_details::occupation_options(&aoww::query::RULES, &world, player, Some(legal_owner)).is_none());
    assert!(crate::query::state_details::occupation_options(&aoww::query::RULES, &world, player, Some(historical_owner)).is_none());
}

#[test]
fn known_none_resisting_identity_is_excluded_without_falling_back_to_history_owner() {
    let (mut world, player, _legal_owner, historical_owner, selected_target, state) = fixture();
    world.occupation.occupation_runtime.states[state].selected = Some(aoww_core::sim::NONE);
    let capital = world.st.states[state].capital;
    assert_eq!(aoww_core::sim::value_flags::resisting_country(&world, state), aoww_core::sim::NONE);

    let snapshot = crate::query::take_snapshot(&aoww::query::RULES, &world);
    let panel = occupation_panel(&world, &snapshot, player);
    assert!(panel.entries.is_empty(), "explicit NONE must not synthesize the 1936 owner as an occupation target");
    assert_eq!(first_occupier(&world, &snapshot), None);
    let details = crate::query::state_details::state_live_details(&aoww::query::RULES, &world, player, capital).unwrap();
    assert!(details.occupation.is_none());
    assert!(crate::query::state_details::occupation_options(&aoww::query::RULES, &world, player, Some(selected_target)).is_none());
    assert!(crate::query::state_details::occupation_options(&aoww::query::RULES, &world, player, Some(historical_owner)).is_none());
}

#[test]
fn release_preview_uses_owned_cores_without_runtime_bindings() {
    use crate::query::government::release_country_command;
    let (mut world, player, owner, target, selected, state) = fixture();
    world.state_grid.state_cores.iter_mut().for_each(Vec::clear);
    world.state_grid.state_cores[state].push(target);
    world.alive[owner as usize] = true;
    world.alive[target as usize] = false;
    assert!(release_country_command(&world, owner, target, false).is_some());
    assert!(release_country_command(&world, player, target, true).is_none());
    assert!(release_country_command(&world, owner, selected, false).is_none());
    world.alive[owner as usize] = false;
    assert!(release_country_command(&world, owner, target, false).is_none());
}
