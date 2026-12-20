#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    use crate::sim::WarMode;
    use crate::sim::World;
    use aoww_core::sim::test_runtime::decay_bombing_war_score;
    use aoww_core::sim::test_runtime::record_air_kill_score;
    use aoww_core::sim::test_runtime::record_bombing_score;
    use aoww_core::sim::test_runtime::record_sunk_convoy_score;

    fn score(w: &World, actor: u16, enemy: u16) -> f64 {
        w.war.war_contribution.iter().find(|r| r.actor == actor && r.enemy == enemy).map_or(0.0, |r| r.score)
    }

    #[test]
    fn air_kills_bombing_and_convoys_score_and_the_bombing_share_decays_monthly() {
        let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "FRA"], 2, 2);
        let mut w = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
        let rules = |k: &str| w.st.peace_rules.value(k);
        let (air, bomb, convoy) =
            (rules("WAR_SCORE_AIR_IC_LOSS_FACTOR"), rules("WAR_SCORE_STRATEGIC_BOMBING_FACTOR"), rules("WAR_SCORE_GAIN_FOR_SUNK_CONVOY"));
        w.wars.declare(0, 1);
        w.wars.declare(2, 1);
        // 100 IC of country 1's planes fall to 0 and 2 firing 3:1; the
        // victim's own entry earns nothing.
        record_air_kill_score(&mut w, 1, 100.0, &[(0, 3.0), (2, 1.0), (1, 5.0)]);
        assert!((score(&w, 0, 1) - 75.0 * air).abs() < 1e-9);
        assert!((score(&w, 2, 1) - 25.0 * air).abs() < 1e-9);
        assert_eq!(score(&w, 1, 0), 0.0);
        record_sunk_convoy_score(&mut w, 0, 1, 4);
        record_bombing_score(&mut w, 0, 1, 500.0);
        let total = 75.0 * air + 4.0 * convoy + 500.0 * bomb;
        assert!((score(&w, 0, 1) - total).abs() < 1e-9);
        assert!((w.countries.bombing_war_score[0].score - 500.0 * bomb).abs() < 1e-9);
        // Not on the first of a month: nothing decays.
        w.day = crate::sim::world_day::day_of((1936, 3, 2));
        decay_bombing_war_score(&mut w);
        assert!((score(&w, 0, 1) - total).abs() < 1e-9);
        // On the first, the bombing share falls by the decay per civilian factory of the bombed country.
        w.day = crate::sim::world_day::day_of((1936, 4, 1));
        let civilian = crate::sim::trade::economy(&w)[1].1.max(0) as f64;
        let cut = (w.st.peace_rules.value("WAR_SCORE_STRAT_BOMBING_DECAY_PER_CIVILIAN_FACTORY") * civilian).min(500.0 * bomb);
        decay_bombing_war_score(&mut w);
        assert!((score(&w, 0, 1) - (total - cut)).abs() < 1e-9);
        assert!((w.countries.bombing_war_score.first().map_or(0.0, |r| r.score) - (500.0 * bomb - cut)).abs() < 1e-9);
    }
}
