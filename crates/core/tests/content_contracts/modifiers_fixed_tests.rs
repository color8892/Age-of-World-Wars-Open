#[cfg(test)]
mod tests {
    #[test]
    fn ordinary_modifier_loaders_retain_tokens_constants_and_advisor_source_completeness() {
        let root = std::env::temp_dir().join(format!("aoww-fixed-acceptance-loaders-{}", std::process::id()));
        for dir in ["ideas", "country_leader", "characters", "technologies", "doctrines"] {
            std::fs::create_dir_all(root.join("common").join(dir)).unwrap();
        }
        std::fs::create_dir_all(root.join("common/decisions/categories")).unwrap();
        std::fs::write(root.join("common/decisions/categories/test.txt"), "test_category = {}").unwrap();
        std::fs::write(root.join("common/decisions/test.txt"), "@good = 4.9999999999999999999999999 @first = 5 @first = 9 test_category = { exact_decision = { modifier = { fascism_acceptance = @good starting_compliance = @good communism_acceptance = @first } } exact_targeted = { targets = { POL } modifier = { fascism_acceptance = @good starting_compliance = @good communism_acceptance = @first } } }").unwrap();
        std::fs::write(root.join("common/ideas/test.txt"), "@good = 4.9999999999999999 @bad = {} @bad = 5 @first = 5 @first = {} ideas = { country = { exact = { modifier = { fascism_acceptance = @good starting_compliance = @good neutrality_acceptance = @bad communism_acceptance = @first } } } }").unwrap();
        std::fs::write(root.join("common/country_leader/test.txt"), "@good = 4.9999999999999999 @bad = {} @bad = 5 @first = 5 @first = {} leader_traits = { exact_trait = { fascism_acceptance = @good starting_compliance = @good neutrality_acceptance = @bad communism_acceptance = @first } legacy_trait = { fascism_acceptance = 7 starting_compliance = -0.000019 } }").unwrap();
        std::fs::write(root.join("common/characters/test.txt"), "characters = { person = { advisor = { slot = political_advisor idea_token = advisor_token traits = { exact_trait legacy_trait } } } }").unwrap();
        std::fs::write(root.join("common/technologies/test.txt"), "@good = 4.9999999999999999 @bad = {} @bad = 5 @first = 5 @first = {} technologies = { exact_tech = { start_year = 1936 fascism_acceptance = @good starting_compliance = @good neutrality_acceptance = @bad communism_acceptance = @first } }").unwrap();
        std::fs::write(root.join("common/doctrines/test.txt"), "@good = 4.9999999999999999 @bad = {} @bad = 5 @first = 5 @first = {} exact_doctrine = { folder = land fascism_acceptance = @good starting_compliance = @good modifiers = { neutrality_acceptance = @bad communism_acceptance = @first } rewards = { { mastery = 1 fascism_acceptance = @good starting_compliance = @good } } }").unwrap();
        let ideas = aoww_core::ideas_data::load(&root.join("common/ideas"));
        let (characters, mut traits) = aoww_core::characters::load(&root, &Default::default());
        let technologies = aoww_core::tech::load(&root).unwrap();
        let doctrines = aoww_core::doctrines::load(&root.join("common/doctrines"));
        let decisions = aoww_core::decisions::load(&root);
        let targeted = aoww_core::targeted_decision_data::TargetedDecisionData::load(&root).unwrap();
        let ordinary = decisions.decisions.iter().find(|d| d.id == "exact_decision").unwrap();
        let targeted = targeted.find_record("test_category", "exact_targeted").unwrap();
        for raw in [ordinary.ideology_acceptance.as_ref().unwrap(), targeted.ideology_acceptance.as_ref().unwrap()] {
            assert_eq!(raw.get("starting_compliance"), Some(Some(499_999)), "starting compliance must precede Script f64 normalization");
            assert_eq!(raw.get("fascism_acceptance"), Some(Some(499_999)), "raw sidecar must precede Script f64 normalization");
            assert_eq!(raw.get("communism_acceptance"), Some(Some(500_000)), "first constant declaration supplies raw source");
        }
        for raw in [
            &ideas.ideas["exact"].ideology_acceptance,
            &traits.ideology_acceptance["exact_trait"],
            &technologies.techs[0].ideology_acceptance,
        ] {
            assert_eq!(raw.get("starting_compliance"), Some(Some(499_999)));
            assert_eq!(raw.get("fascism_acceptance"), Some(Some(499_999)));
            assert_eq!(raw.get("neutrality_acceptance"), Some(None), "first malformed constant is not replaced by a later declaration");
            assert_eq!(raw.get("communism_acceptance"), Some(Some(500_000)), "first valid constant survives a later duplicate");
        }
        let node = &doctrines.nodes["exact_doctrine"];
        assert_eq!(node.ideology_acceptance[0].get("starting_compliance"), Some(Some(499_999)));
        assert_eq!(node.rewards[0].ideology_acceptance[0].get("starting_compliance"), Some(Some(499_999)));
        assert_eq!(node.ideology_acceptance[0].get("fascism_acceptance"), Some(Some(499_999)));
        assert_eq!(node.ideology_acceptance[1].get("neutrality_acceptance"), Some(None));
        assert_eq!(node.rewards[0].ideology_acceptance[0].get("fascism_acceptance"), Some(Some(499_999)));
        let mut generated = aoww_core::ideas_data::IdeaData::default();
        aoww_core::characters::register_ideas(&characters, &traits, &mut generated);
        assert_eq!(generated.ideas["advisor_token"].ideology_acceptance.get("fascism_acceptance"), Some(Some(1_199_999)));
        assert_eq!(generated.ideas["advisor_token"].ideology_acceptance.get("starting_compliance"), Some(Some(499_998)));
        // A partial/legacy source must poison the same key even when another
        // trait retained a valid contribution to it.
        traits.ideology_acceptance.remove("legacy_trait");
        generated.ideas.clear();
        aoww_core::characters::register_ideas(&characters, &traits, &mut generated);
        assert_eq!(generated.ideas["advisor_token"].ideology_acceptance.get("fascism_acceptance"), Some(None));
        assert_eq!(generated.ideas["advisor_token"].ideology_acceptance.get("starting_compliance"), Some(None));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
