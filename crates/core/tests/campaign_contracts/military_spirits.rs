#[cfg(test)]
mod tests {
    #[cfg(feature = "real-data-tests")]
    use aoww_core::sim::Command;
    use aoww_core::sim::CountryId;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::World;
    #[cfg(feature = "real-data-tests")]
    use aoww_core::testkit::scenarios::complete_focus_by_id;
    #[cfg(feature = "real-data-tests")]
    use aoww_core::testkit::scenarios::completed_focus;
    use aoww_core::testkit::scenarios::set_military_spirit;
    use aoww_core::testkit::script;
    use aoww_sim_land::military_spirits::spirit_price;

    #[test]
    fn price_rejects_invalid_and_uses_hundredths_rounding() {
        assert_eq!(spirit_price(50, 0.0).unwrap(), 5000);
        assert_eq!(spirit_price(50, -0.1).unwrap(), 4500);
        assert!(spirit_price(-1, 0.0).is_err());
        assert!(spirit_price(50, f64::NAN).is_err());
        assert!(spirit_price(50, -2.0).is_err());
        assert!(spirit_price(i64::MAX, 1.0).is_err());
    }

    fn fixture() -> World {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
        let data = std::sync::Arc::make_mut(&mut st.idea_data);
        data.categories.insert(
            "naval_command_spirit".into(),
            aoww_core::ideas_data::IdeaCategorySource {
                kind: Some("navy_spirit".into()),
                slots: vec!["naval_command_spirit".into()],
                cost: Some(50),
                removal_cost: Some(-1),
                ambiguous: false,
            },
        );
        for (id, remove, add) in [
            ("old_spirit", Some("set_country_flag = spirit_removed"), None),
            (
                "new_spirit",
                None,
                Some(
                    "set_country_flag = spirit_added IF = { limit = { has_country_flag = spirit_removed } set_country_flag = spirit_order_ok }",
                ),
            ),
        ] {
            data.ideas.insert(
                id.into(),
                aoww_core::ideas_data::IdeaDef {
                    category: "naval_command_spirit".into(),
                    ledger: Some("navy".into()),
                    visible: Some(script("always=yes")),
                    allowed: Some(script("always=yes")),
                    available: Some(script("always=yes")),
                    on_remove: remove.map(script),
                    on_add: add.map(script),
                    ..Default::default()
                },
            );
        }
        w.experience.navy_experience[0] = 10000;
        w.experience.army_experience[0] = 123;
        w.air.experience[0] = 456;
        w
    }

    #[test]
    fn replacement_charges_only_navy_and_runs_both_callbacks() {
        let mut w = fixture();
        w.politics.ideas[0].push("old_spirit".into());
        let before_pp = w.politics.political_power[0];
        set_military_spirit(&mut w, CountryId(0), "new_spirit").unwrap();
        assert_eq!(w.experience.navy_experience[0], 5000);
        assert_eq!((w.experience.army_experience[0], w.air.experience[0]), (123, 456));
        assert_eq!(w.politics.political_power[0], before_pp);
        assert!(!w.politics.ideas[0].contains(&"old_spirit".into()));
        assert!(w.politics.ideas[0].contains(&"new_spirit".into()));
        assert!(w.script_vars.flags[0].contains("spirit_removed"));
        assert!(w.script_vars.flags[0].contains("spirit_added"));
        assert!(w.script_vars.flags[0].contains("spirit_order_ok"));
        aoww_core::assert_world_unchanged!(w, {
            assert!(set_military_spirit(&mut w, CountryId(0), "new_spirit").is_err());
        });
    }

    #[test]
    fn false_unknown_and_insufficient_leave_world_unchanged() {
        for condition in ["always=no", "aoww_unknown_spirit_condition=yes"] {
            let mut w = fixture();
            std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).idea_data).ideas.get_mut("new_spirit").unwrap().available =
                Some(script(condition));
            let before = aoww_core::testkit::world_bytes(&w);
            assert!(set_military_spirit(&mut w, CountryId(0), "new_spirit").is_err());
            assert_eq!(aoww_core::testkit::world_bytes(&w), before);
        }
        let mut w = fixture();
        w.experience.navy_experience[0] = 4999;
        aoww_core::assert_world_unchanged!(w, {
            assert!(set_military_spirit(&mut w, CountryId(0), "new_spirit").unwrap_err().to_string().contains("insufficient"));
        });
    }

    #[cfg(feature = "real-data-tests")]
    #[test]
    fn native_night_spirit_header_reader_one_eight_continuation() {
        let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
        let c = w.st.tags.iter().position(|tag| tag == "GER").expect("GER exists");
        let owner = c as u16;
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Country(aoww_core::sim::CountryCommand::SetGrandDoctrine {
                owner: CountryId(owner),
                doctrine: "new_base_strike".into(),
            })],
        );
        assert!(
            w.research.doctrines.grand_doctrines[c].iter().any(|id| id == "new_base_strike"),
            "formal grand doctrine command succeeded"
        );
        let folder = &w.st.doctrine_data.nodes["new_base_strike"].folder;
        assert_eq!(
            w.research.doctrines.grand_doctrines[c]
                .iter()
                .filter(|id| w.st.doctrine_data.nodes.get(*id).is_some_and(|node| &node.folder == folder))
                .count(),
            1
        );
        w.experience.navy_experience[c] = 50000;
        assert!(
            aoww_core::sim::military_spirits::military_spirit_options(&w, CountryId(owner))
                .iter()
                .any(|r| r.id == "night_fighting_spirit" && r.reason.is_none())
        );
        let before = w.experience.navy_experience[c];
        let cost = aoww_core::sim::military_spirits::military_spirit_check(&w, CountryId(owner), "night_fighting_spirit").unwrap();
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Operations(aoww_core::sim::OperationsCommand::SetMilitarySpirit {
                owner: CountryId(owner),
                idea: "night_fighting_spirit".into(),
            })],
        );
        assert_eq!(w.experience.navy_experience[c], before - cost);
        assert_eq!(w.countries.country_mods[c].night_spotting_chance, 0.1);
        let path = aoww_core::testkit::TempSave::new("spirit-native");
        aoww_core::sim::save_state::save_to(&w, &path).expect("valid complete Header");
        let raw = aoww_core::save::read(&path).unwrap();
        let mut loaded = w.clone();
        aoww_core::testkit::load_complete(&mut loaded, raw).expect("actual validated reader");
        assert_eq!(loaded.countries.country_mods[c].night_spotting_chance, 0.1);
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
        let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
        let p8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
        p1.install(|| aoww_core::sim::world_day::step_day(&mut w));
        p8.install(|| aoww_core::sim::world_day::step_day(&mut loaded));
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    }

    #[cfg(feature = "real-data-tests")]
    #[test]
    fn native_ger_eth_scripted_naval_academy_conditions() {
        let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
        let ger = data.tag("GER").unwrap();
        let eth = data.tag("ETH").unwrap();
        assert!(w.st.decision_data.scripted_triggers.contains_key("has_naval_academy"));
        let academy = script("has_naval_academy=yes");
        assert_eq!(aoww_core::script::conditions::trigger(&w, &academy, ger), Some(true));
        assert_eq!(aoww_core::script::conditions::trigger(&w, &academy, eth), Some(false));
        complete_focus_by_id(&mut w, eth, "ETH_asmera_naval_college");
        assert!(completed_focus(&w, eth, "ETH_asmera_naval_college"));
        assert_eq!(aoww_core::script::conditions::trigger(&w, &academy, eth), Some(true));
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &script("has_naval_academy=yes aoww_unknown_spirit_condition=yes"), eth),
            None
        );
    }

    #[test]
    fn malformed_selector_gate_refuses_without_debit() {
        let mut w = fixture();
        std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).idea_data)
            .ideas
            .get_mut("new_spirit")
            .unwrap()
            .spirit_condition_invalid = true;
        aoww_core::testkit::assert_world_unchanged!(
            w,
            assert!(set_military_spirit(&mut w, CountryId(0), "new_spirit").unwrap_err().to_string().contains("malformed"))
        );
    }
}
