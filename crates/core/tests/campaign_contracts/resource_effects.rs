#[cfg(test)]
mod tests {
    use aoww_core::sim::CountryId;
    use aoww_core::sim::FULL;
    use aoww_core::sim::ResourceSabotage;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::World;
    use aoww_core::sim::res;
    use aoww_core::testkit::scenarios::change_state_resource;
    use aoww_core::testkit::scenarios::tick_resistance_activity;
    use aoww_world::state::resource_effects::TimedResourceChange;
    #[test]
    fn economic_resource_concessions_follow_controller_and_roundtrip() {
        let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
        w.resources.state_resources[0][aoww_core::sim::res::OIL] = 20;
        w.state_grid.state_eff.fill(aoww_core::sim::FULL);
        let grantor = aoww_core::sim::world_map_state::state_holder(&w, 0);
        let receiver = if grantor == 0 { 1 } else { 0 };
        let receiver_tag = w.st.tag_lookup.iter().find(|(_, c)| **c == receiver).unwrap().0.clone();
        let id = w.st.states[0].id;
        let before = aoww_core::sim::trade::resource_production(&w);
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("give_resource_rights = {{ receiver = {receiver_tag} state = {id} resources = {{ oil }} }}")),
            grantor,
        );
        let after = aoww_core::sim::trade::resource_production(&w);
        assert_eq!(before[grantor as usize][0] - after[grantor as usize][0], 20);
        assert_eq!(after[receiver as usize][0] - before[receiver as usize][0], 20);
        let path = aoww_core::testkit::TempSave::new("rights");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut loaded = w.clone();
        loaded.resources.resource_rights.clear();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(loaded.resources.resource_rights, w.resources.resource_rights);
        assert_eq!(aoww_core::sim::trade::resource_production(&loaded), after);
        loaded.controller[loaded.st.states[0].capital as usize] = aoww_types::CountryId(receiver);
        assert_eq!(aoww_core::sim::trade::resource_production(&loaded)[grantor as usize][0], after[grantor as usize][0]);
        loaded.controller[loaded.st.states[0].capital as usize] = aoww_types::CountryId(grantor);
        aoww_core::script::effect_dispatch::run_effects(&mut loaded, &script(&format!("remove_resource_rights = {id}")), receiver);
        assert!(loaded.resources.resource_rights.is_empty());
        assert_eq!(aoww_core::sim::trade::resource_production(&loaded), before);
    }
    use aoww_core::testkit::script;
    fn world() -> World {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        w.resources.state_resources[0][res::OIL] = 10;
        w.state_grid.state_eff.fill(FULL);
        w
    }
    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aoww-resource-{}-{name}.aoww", std::process::id()))
    }

    #[test]
    fn country_modifiers_raise_and_grant_resources() {
        let mut w = world();
        let owner = w.state_owner[0].index();
        let now = |w: &World| {
            let out = aoww_core::sim::trade::resource_production(w);
            (out[owner][res::OIL], out[owner][res::STEEL])
        };
        let (oil, steel) = now(&w);
        let mods = &mut w.countries.country_mods[owner];
        mods.add("local_resources_factor", 0.5);
        mods.add("local_resources_oil_factor", 0.5);
        mods.add("country_resource_steel", 7.0);
        assert_eq!(now(&w), (oil * 2, steel + 7));
        // A researched technology reaches extraction through the refreshed country modifiers.
        let mut w = world();
        let mut excavation = aoww_core::tech::Technology { id: "excavation".into(), ..Default::default() };
        excavation.country_modifiers.add("local_resources_factor", 0.3);
        std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).tech).techs = vec![excavation];
        w.research.researched[owner] = vec![false];
        aoww_core::testkit::scenarios::refresh_country_mods(&mut w);
        assert_eq!(now(&w).0, oil);
        w.research.researched[owner][0] = true;
        aoww_core::testkit::scenarios::refresh_country_mods(&mut w);
        assert_eq!(now(&w).0, oil + oil * 3 / 10);
    }

    #[test]
    fn timed_resource_rewards_expire_without_erasing_permanent_changes() {
        let mut w = world();
        change_state_resource(&mut w, 0, res::OIL, 8, 2).unwrap();
        change_state_resource(&mut w, 0, res::OIL, 3, 0).unwrap();
        let check = |w: &World, amount: i32| {
            use aoww_core::script::conditions::{test_state_conditions, trigger};
            let owner = w.state_owner[0].raw();
            let condition = script(&format!("oil = {amount}"));
            assert_eq!(test_state_conditions(w, &condition, 0), Some(true));
            assert_eq!(trigger(w, &condition, owner), Some(true));
            assert_eq!(trigger(w, &script("oil > 0"), 1), Some(false));
            assert_eq!(trigger(w, &script("has_resources_in_country = { resource = missing amount > 0 }"), owner), None);
            assert_eq!(trigger(w, &script("has_resources_in_country = { resource = oil amount > missing }"), owner), None);
        };
        check(&w, 21);
        let file = path("roundtrip");
        aoww_core::sim::save_state::save_to(&w, &file).unwrap();
        let expected = aoww_core::sim::world_day::checksum(&w);
        let mut loaded = world();
        aoww_core::sim::save_state::load_from(&mut loaded, &file).unwrap();
        std::fs::remove_file(file).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), expected);
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&loaded, 0)[res::OIL], 21);
        aoww_core::sim::world_day::step_day(&mut loaded);
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&loaded, 0)[res::OIL], 21);
        aoww_core::sim::world_day::step_day(&mut loaded);
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&loaded, 0)[res::OIL], 13);
        check(&loaded, 13);
        aoww_core::sim::world_day::step_day(&mut loaded);
        assert!(loaded.resources.timed_resource_changes.is_empty());
        assert_eq!(loaded.commerce.trade.res_production[0][res::OIL], 13);
    }

    #[test]
    fn resource_rewards_follow_the_state_and_survive_separate_sabotage() {
        let mut w = world();
        change_state_resource(&mut w, 0, res::OIL, 8, 0).unwrap();
        w.resources.resource_sabotage.push(ResourceSabotage { state: 0, res: res::OIL as u8, amount: 6, until: 5 });
        assert_eq!(aoww_core::sim::trade::resource_production(&w)[0][res::OIL], 12);
        aoww_core::testkit::scenarios::set_state_core(&mut w, 0, CountryId(1), true);
        w.state_owner[0] = aoww_types::CountryId(1);
        for &p in &w.st.states[0].provinces {
            w.controller[p as usize] = aoww_types::CountryId(1);
        }
        assert_eq!(aoww_core::sim::trade::resource_production(&w)[0][res::OIL], 0);
        assert_eq!(aoww_core::sim::trade::resource_production(&w)[1][res::OIL], 12);
        w.day = 5;
        tick_resistance_activity(&mut w);
        assert_eq!(aoww_core::sim::trade::resource_production(&w)[1][res::OIL], 18);
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&w, 0)[res::OIL], 18);
    }

    #[test]
    fn signed_temporary_changes_sum_before_clamping_and_expire_independently() {
        let mut a = world();
        let mut b = world();
        change_state_resource(&mut a, 0, res::OIL, -50, 1).unwrap();
        change_state_resource(&mut a, 0, res::OIL, 40, 2).unwrap();
        change_state_resource(&mut b, 0, res::OIL, 40, 2).unwrap();
        change_state_resource(&mut b, 0, res::OIL, -50, 1).unwrap();
        assert_eq!(
            aoww_core::sim::resource_effects::state_resource_deposits(&a, 0),
            aoww_core::sim::resource_effects::state_resource_deposits(&b, 0)
        );
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&a, 0)[res::OIL], 0);
        a.day = 1;
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&a, 0)[res::OIL], 50);
        a.day = 2;
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&a, 0)[res::OIL], 10);
        change_state_resource(&mut a, 0, res::OIL, -50, 0).unwrap();
        assert_eq!(a.resources.state_resources[0][res::OIL], 0);
    }

    #[test]
    fn invalid_resource_effects_do_not_mutate_the_world() {
        let mut w = world();
        let before = aoww_core::sim::world_day::checksum(&w);
        let id = w.st.states[0].id;
        for effect in [
            "add_resource = { type = oil amount = 4 state = 4294967295 }".to_string(),
            format!("add_resource = {{ type = imaginary amount = 4 state = {id} }}"),
            format!("add_resource = {{ type = oil amount = 4.5 state = {id} }}"),
            format!("add_resource = {{ type = oil amount = 4 state = {id} days = -1 }}"),
            "add_resource = { type = oil amount = 4 }".to_owned(),
        ] {
            aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&effect), 0);
            assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "{effect}");
        }
    }

    #[test]
    fn corrupt_resource_indices_and_deposit_lengths_are_rejected_on_load() {
        for variant in 0..2 {
            let mut w = world();
            if variant == 0 {
                w.resources.state_resources.pop();
            } else {
                w.resources.timed_resource_changes.push(TimedResourceChange { state: 0, resource: 255, amount: 1, until: 30 });
            }
            let file = path(&format!("invalid-{variant}"));
            aoww_core::sim::save_state::save_to(&w, &file).unwrap();
            let mut loaded = world();
            assert!(aoww_core::sim::save_state::load_from(&mut loaded, &file).is_err());
            std::fs::remove_file(file).unwrap();
        }
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn vanilla_italian_oil_focus_reward_adds_eight_deposit_units() {
        let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
            return;
        };
        let ita = data.tag("ITA").unwrap();
        let state = w.st.states.iter().position(|s| s.id == 662).unwrap();
        let reward = data
            .focus
            .trees
            .iter()
            .flat_map(|t| t.focuses.iter())
            .find(|f| f.id == "ITA_prospect_for_oil")
            .unwrap()
            .reward
            .clone()
            .unwrap();
        let before = aoww_core::sim::resource_effects::state_resource_deposits(&w, state)[res::OIL];
        aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, ita);
        assert_eq!(aoww_core::sim::resource_effects::state_resource_deposits(&w, state)[res::OIL], before + 8);
        assert!(w.script_vars.state_flags[state].contains("sirte_oil_developed"));
    }
}
