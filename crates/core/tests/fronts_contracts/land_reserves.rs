#[cfg(test)]
mod tests {
    use aoww_core::save::Bin;
    use aoww_core::sim::CountryId;
    use aoww_core::sim::DivisionKind;
    use aoww_core::sim::DivisionTemplate;
    use aoww_core::sim::FULL;
    use aoww_core::sim::NO_HOP;
    use aoww_core::sim::WarMode;
    use aoww_core::testkit::scenarios::capture_from_fallen;
    use aoww_core::testkit::scenarios::refresh_template_combat;
    use aoww_core::testkit::steps::declare_war;
    use aoww_sim_land::land_reserves::state_land_reserves;
    use std::sync::Arc;

    use aoww_sim_land::combat;
    #[test]
    fn routed_front_keeps_battle_active_across_hourly_batch_and_saved_continuation() {
        let (mut w, _, _, _) = aoww_core::testkit::hq::fixture();
        declare_war(&mut w, CountryId(0), CountryId(1));
        w.divisions.clear();
        let infantry = Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.get_mut("infantry").unwrap();
        infantry.max_strength = 25.0;
        infantry.max_organisation = 60.0;
        for owner in [0, 1] {
            w.training_state.templates[owner][0] = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
        }
        refresh_template_combat(&mut w);
        aoww_core::testkit::steps::rebuild_front(&mut w);
        let (at, p) = w
            .controller
            .iter()
            .enumerate()
            .find_map(|(p, &c)| {
                (c == 1).then(|| w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == 0).map(|&q| (q, p as u32))).flatten()
            })
            .unwrap();
        let mut attack = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), at, DivisionKind::Infantry, 0);
        let mut defend = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), p, DivisionKind::Infantry, 0);
        attack.strength = FULL;
        attack.org = FULL;
        defend.strength = FULL;
        defend.org = FULL;
        attack.manual = true;
        attack.next = p;
        attack.order = NO_HOP;
        defend.manual = true;
        let ids = [attack.id, defend.id];
        w.divisions.extend([attack, defend]);
        let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        defines.reinforce_chance = 0.0;
        defines.speed_reinforcement_bonus = 0.0;
        defines.army_initiative_reinforce_factor = 0.0;
        // Both units are reserves of a continuing battle whose old line has
        // routed. Zero chance must stay zero through all 24 hourly phases.
        w.army_command.land_reserve_front.clear();
        w.army_command.land_reserve_battles = vec![p];
        aoww_core::testkit::steps::hours(&mut w);
        assert!(w.army_command.land_reserve_front.is_empty(), "a new day cannot refill a continuing battle without rolls");
        assert!(w.army_command.land_reserve_battles.contains(&p));
        assert!(w.divisions.iter().filter(|d| ids.contains(&d.id)).all(|d| d.strength == FULL));
        let bytes = aoww_core::testkit::encode_world(&w).unwrap();
        let mut resumed = w.clone();
        resumed.army_command.land_reserve_front.clear();
        resumed.army_command.land_reserve_battles.clear();
        aoww_core::testkit::decode_world(&mut resumed, bytes).unwrap();
        w.day += 1;
        resumed.day += 1;
        aoww_core::testkit::steps::hours(&mut w);
        aoww_core::testkit::steps::hours(&mut resumed);
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
        assert!(w.army_command.land_reserve_front.is_empty());
        assert!(w.army_command.land_reserve_battles.contains(&p));
    }
    #[test]
    fn fallen_positive_strength_cleanup_preserves_live_reserves_and_full_save_continuation() {
        // Hourly participation accepts strength > 0; daily wreck cleanup
        // removes <= 50. Exercise both positive endpoints of that seam.
        for fallen_strength in [1, 50] {
            let (mut w, _) = aoww_core::testkit::world(WarMode::None);
            declare_war(&mut w, CountryId(0), CountryId(1));
            w.divisions.clear();
            let (at, p) = w
                .controller
                .iter()
                .enumerate()
                .find_map(|(p, &c)| {
                    (c == 1)
                        .then(|| w.st.map.neighbors(p).iter().find(|&&q| w.controller[q as usize] == 0).map(|&q| (q, p as u32)))
                        .flatten()
                })
                .unwrap();
            let mut fallen = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), at, DivisionKind::Infantry, 0);
            let mut attack = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), at, DivisionKind::Infantry, 0);
            let mut defend = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), p, DivisionKind::Infantry, 0);
            fallen.strength = fallen_strength;
            for d in [&mut fallen, &mut attack, &mut defend] {
                d.manual = true;
                d.org = FULL;
            }
            attack.next = p;
            let (dead, a, d) = (fallen.id, attack.id, defend.id);
            w.divisions.extend([fallen, attack, defend]);
            w.army_command.land_reserve_front = vec![(dead, p), (a, p), (d, p)];
            w.army_command.land_reserve_front.sort_unstable();
            w.army_command.land_reserve_battles = vec![p];
            let mut before = Bin::writer();
            state_land_reserves(&mut w, &mut before);
            before.written().expect("positive-strength participants are valid before cleanup");

            let st = w.st.clone();
            capture_from_fallen(&mut w, &st);
            // No explicit reconcile here: the actual deletion lifecycle must
            // retire identities before the externally observable save boundary.
            assert!(!w.divisions.iter().any(|v| v.id == dead));
            assert_eq!(w.army_command.land_reserve_front, vec![(a, p), (d, p)]);
            assert_eq!(w.army_command.land_reserve_battles, vec![p]);
            let checksum = aoww_core::sim::world_day::checksum(&w);
            let payload = aoww_core::testkit::world_bytes(&w);
            let path = aoww_core::testkit::TempSave::new("fallen-reserve");
            aoww_core::sim::save_state::save_to(&w, &path).expect("cleanup permits immediate complete Header save");
            assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "writer is pure");
            assert_eq!(aoww_core::testkit::world_bytes(&w), payload);
            let bytes = std::fs::read(&path).unwrap();
            let (mut resumed, _) = aoww_core::testkit::world(WarMode::None);
            aoww_core::sim::save_state::load_from(&mut resumed, &path).expect("fresh world restores full Header save");
            assert_eq!(aoww_core::sim::world_day::checksum(&resumed), checksum);
            assert_eq!(aoww_core::testkit::world_bytes(&resumed), payload);
            aoww_core::sim::save_state::save_to(&resumed, &path).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), bytes);

            aoww_core::testkit::steps::hours(&mut w);
            aoww_core::testkit::steps::hours(&mut resumed);
            assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&resumed));
            assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
            assert!(!w.army_command.land_reserve_front.iter().any(|&(id, _)| id == dead));
        }
    }

    #[test]
    fn continuing_battle_reserves_roll_even_when_its_previous_line_has_routed() {
        let candidates = vec![(0, 1.0, 1.0), (1, 1.0, 1.0)];
        assert!(combat::pick_front_for_battle(candidates.clone(), 20.0, true, |_| false, |_| 20.0, |_| 0.02, |_| 0.9).is_empty());
        assert_eq!(combat::pick_front_for_battle(candidates.clone(), 20.0, true, |_| false, |_| 20.0, |_| 0.02, |_| 0.0).len(), 1);
        assert_eq!(combat::pick_front_for_battle(candidates, 20.0, false, |_| false, |_| 20.0, |_| 0.02, |_| 0.9).len(), 2);
    }
}
