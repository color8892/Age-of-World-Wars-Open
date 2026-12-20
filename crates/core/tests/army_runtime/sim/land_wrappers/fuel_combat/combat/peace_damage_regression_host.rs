#[cfg(test)]
mod peace_damage_regression {
    use crate::sim::DivisionKind;
    use crate::sim::FULL;
    use crate::sim::WarMode;
    use aoww_sim_land::combat::BattleView;
    use aoww_sim_land::combat::side::Side;
    use aoww_world::state::division_template::DivProfile;

    #[test]
    pub(in crate::sim) fn contribution_attribution_preserves_tactics_and_targeted_attack_is_pair_scoped() {
        let (w, _) = crate::testkit::world(WarMode::None);
        let victim = w.divisions.iter().position(|d| d.owner == 0).unwrap();
        let attacker = w.divisions.iter().position(|d| d.owner == 1).unwrap();
        let mut p = DivProfile::fallback(DivisionKind::Infantry);
        p.armor = 0.;
        p.piercing = 100.;
        p.defense = 0.;
        p.breakthrough = 0.;
        let side = Side { front: vec![(victim, p, 1., 1.)], ..Default::default() };
        // This total intentionally differs from the raw division guns: tactics already modified it.
        let enemy = Side { front: vec![(attacker, p, 1., 1.)], attacks: 37.25, piercing: 100., ..Default::default() };
        let named = aoww_core::sim::test_runtime::named_division_combat(&w);
        let damage = |pairs: &[(u16, u16, f32, f32, f32)], credit: bool| {
            let mut org = vec![0; w.divisions.len()];
            let mut strength = vec![0; w.divisions.len()];
            let ledger = std::cell::RefCell::new(Vec::new());
            let bt = BattleView {
                intel_credit: None,
                peace_credit: if credit { Some(&ledger) } else { None },
                targeted_combat: pairs,
                extras: Default::default(),
                active_ciphers: &[],
                paradrops: &[],
                day: 0,
                landings: &[],
                hour: 0,
                divisions: &w.divisions,
                div_start: &[],
                div_list: &[],
                tc: &w.countries.template_combat,
                named_combat: &named,
                orders: &[],
                dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut org),
                dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut strength),
                reserve: None,
            };
            side.take(&bt, &w.st.defines, &enemy, false, 1.);
            strength[victim]
        };
        let df = &w.st.defines;
        let hp = (1. - df.avoid_hit_chance_no_def / 100.) * enemy.attacks * ((df.str_dice + 1.) / 2.) * df.str_damage_modifier;
        let expected = ((hp / p.hp.max(0.01)) * FULL as f32 * 1000.).min(i32::MAX as f32 / 4.) as i32;
        assert_eq!(damage(&[], false), expected, "exact pre-ledger arithmetic including tactical total");
        assert_eq!(damage(&[], true), expected, "recording contributions cannot change damage");
        assert_eq!(damage(&[(1, 0, 0., 0., 0.)], true), expected, "zero targeted pair preserves the exact baseline");
        assert_eq!(damage(&[(1, 1, 1., 0., 0.)], true), expected, "an unrelated pair does not buff this battle");
        let boosted = damage(&[(1, 0, 1., 0., 0.)], true);
        assert!((boosted - expected * 2).abs() <= 1, "the matching attacker bonus doubles damage after tactics");
    }
}
