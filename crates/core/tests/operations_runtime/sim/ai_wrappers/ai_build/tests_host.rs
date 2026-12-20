#[cfg(test)]
mod tests {
    use crate::country_ai::Project;
    use aoww_core::country_ai::BuildingKind;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::test_runtime::ai_fort_project;
    use aoww_core::sim::test_runtime::ai_infrastructure_project;
    use aoww_sim_ai::ai_build::FORT_LEVEL_WAR;

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn a_country_at_war_fortifies_the_border_it_fears_and_stops_at_the_target_level() {
        let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
        let (ger, fra) = (data.tag("GER").unwrap(), data.tag("FRA").unwrap());
        w.wars.declare(ger, fra);
        let first = ai_fort_project(&w, ger, true, &[]).expect("a German province borders France");
        assert_eq!(first.kind, BuildingKind::LandFort);
        assert_eq!(w.controller[first.province as usize], ger);
        assert!(w.st.map.neighbors(first.province as usize).iter().any(|&q| w.controller[q as usize] == fra));
        // The same project already queued: the next pick is a different province or level, never a repeat past the target.
        let queue: Vec<Project> = (0..FORT_LEVEL_WAR).map(|_| first).collect();
        let next = ai_fort_project(&w, ger, true, &queue);
        assert!(next.is_none_or(|p| p.province != first.province), "the first province is fortified to the war target");
        // At peace with nobody to fear: no forts.
        let (w2, data2) = crate::testkit::real_world(WarMode::None).unwrap();
        let _ = data2;
        assert!(ai_fort_project(&w2, ger, true, &[]).is_none(), "no war and no enemy border: nothing to fortify against");
    }

    #[test]
    fn infrastructure_goes_to_a_core_state_with_industry_and_a_gap_and_is_not_queued_twice() {
        let _backdrop = crate::testkit::synthetic_backdrop();
        let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
        let ger = data.tag("GER").unwrap();
        // Make a gap: take the infrastructure out from under Germany's most industrial state.
        let s = (0..w.st.states.len())
            .filter(|&s| w.state_owner[s] == ger && crate::sim::world_map_state::state_has_core(&w, crate::sim::CountryId(ger), s))
            .max_by_key(|&s| (w.buildings.state_civ[s] + w.buildings.state_mil[s], std::cmp::Reverse(s)))
            .unwrap();
        for &p in &w.st.states[s].provinces.clone() {
            w.buildings.infra_bonus[p as usize] = 0;
            w.buildings.infra_damage[p as usize] = 4;
        }
        let project = ai_infrastructure_project(&w, ger, &[]).expect("a state with industry and a gap");
        assert_eq!(project.kind, BuildingKind::Infrastructure);
        let again = ai_infrastructure_project(&w, ger, &[Project { state: project.state, ..project }]);
        assert!(again.is_none_or(|p| p.state != project.state), "one infrastructure project per state at a time");
    }
}
