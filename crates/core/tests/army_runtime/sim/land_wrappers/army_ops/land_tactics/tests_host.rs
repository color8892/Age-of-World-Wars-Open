#[cfg(test)]
mod integration_tests {
    use crate::sim::WarMode;
    use crate::sim::World;
    fn fixture() -> (World, u16) {
        let (w, data) = crate::testkit::real_world(WarMode::None).expect("real data required");
        (w, data.tag("ITA").unwrap())
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn military_tactics_doctrine_rewards_unlock_only_after_their_actual_milestone() {
        let (mut w, c) = fixture();
        assert!(w.st.land_tactics.tactics.len() >= 40);
        assert!(w.st.land_tactics.diagnostics.is_empty(), "{:?}", w.st.land_tactics.diagnostics);
        let before = aoww_sim_land::land_tactics::unlocked_tactics(&w, c);
        let original_grand = w.research.doctrines.grand_doctrines[c as usize].clone();
        let id =
            w.st.doctrine_data
                .nodes
                .values()
                .filter(|n| n.folder == "land" && !n.tactics.is_empty())
                .min_by_key(|n| &n.id)
                .unwrap()
                .id
                .clone();
        w.research.doctrines.grand_doctrines[c as usize] = vec![id.clone()];
        let expected = &w.st.doctrine_data.nodes[&id].tactics;
        for t in expected {
            assert!(aoww_sim_land::land_tactics::unlocked_tactics(&w, c).contains(t));
        }
        let grand =
            w.st.doctrine_data
                .nodes
                .values()
                .filter(|n| n.milestones.iter().any(|r| !r.tactics.is_empty()))
                .min_by_key(|n| &n.id)
                .unwrap()
                .clone();
        let i = grand.milestones.iter().position(|r| !r.tactics.is_empty()).unwrap();
        let track = grand.tracks[i].clone();
        let sub = w.st.doctrine_data.nodes.values().filter(|n| n.track == track).min_by_key(|n| &n.id).unwrap().id.clone();
        w.research.doctrines.grand_doctrines[c as usize] = vec![grand.id.clone()];
        w.research.doctrines.doctrine_progress[c as usize] =
            vec![crate::sim::doctrine_progress::DoctrineProgress { grand: grand.id, track, sub, ..Default::default() }];
        let without = aoww_sim_land::land_tactics::unlocked_tactics(&w, c);
        w.research.doctrines.doctrine_progress[c as usize][0].milestone = true;
        let with = aoww_sim_land::land_tactics::unlocked_tactics(&w, c);
        for t in &grand.milestones[i].tactics {
            assert!(with.contains(t));
        }
        assert!(grand.milestones[i].tactics.iter().any(|t| !without.contains(t)), "unearned milestone must not grant its tactics");
        w.research.doctrines.doctrine_progress[c as usize].clear();
        let s = crate::pdx::Script::from_block(&crate::pdx::parse("enable_tactic = tactic_blitz").0, &Default::default());
        crate::script::effect_dispatch::run_effects(&mut w, &s, c);
        assert!(w.combat.tactics.enabled_tactics[c as usize].contains("tactic_blitz"));
        w.research.doctrines.grand_doctrines[c as usize] = original_grand;
        assert_eq!(aoww_sim_land::land_tactics::unlocked_tactics(&w, c), before.into_iter().chain(["tactic_blitz".into()]).collect());
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn military_tactics_actual_hourly_war_is_thread_identical_and_survives_save() {
        let (mut w, _) = crate::testkit::real_world(WarMode::Historical).expect("real data required");
        w.focus.manual.fill(true);
        let mut other = w.clone();
        rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| {
            crate::sim::world_day::step_day(&mut w);
        });
        rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| {
            crate::sim::world_day::step_day(&mut other);
        });
        assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&other));
        assert!(
            w.combat
                .tactics
                .land_tactics
                .iter()
                .flatten()
                .any(|s| s.rounds > 0 && s.attacker_tactic.is_some() && s.defender_tactic.is_some()),
            "Italy/Ethiopia uses the real hourly tactic path"
        );
        let path = crate::testkit::TempSave::new("military-tactics");
        crate::sim::save_state::save_to(&w, &path).unwrap();
        let mut restored = w.clone();
        restored.combat.tactics.land_tactics.fill(None);
        crate::sim::save_state::load_from(&mut restored, &path).unwrap();
        assert_eq!(restored.combat.tactics.land_tactics, w.combat.tactics.land_tactics);
        assert_eq!(crate::sim::world_day::checksum(&restored), crate::sim::world_day::checksum(&w));
        crate::sim::world_day::step_day(&mut w);
        crate::sim::world_day::step_day(&mut restored);
        assert_eq!(crate::sim::world_day::checksum(&restored), crate::sim::world_day::checksum(&w));
    }
}
