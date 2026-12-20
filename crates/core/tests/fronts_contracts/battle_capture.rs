#[cfg(test)]
mod tests {
    use aoww_core::sim::CountryId;
    use aoww_core::sim::DivisionKind;
    use aoww_core::sim::FULL;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::World;
    use aoww_core::testkit::scenarios::capture_from_fallen;
    use aoww_core::testkit::scenarios::settle_battle_capture;
    use aoww_core::testkit::steps::declare_war;
    use aoww_sim_land::battle_capture::capture_share;
    use aoww_sim_land::support_companies::support_of;

    fn world() -> Option<(World, u16, u16)> {
        let (w, data) = aoww_core::testkit::real_world(WarMode::None)?;
        Some((w, data.tag("GER").unwrap(), data.tag("POL").unwrap()))
    }

    /// A division of `owner` standing in `province`, left with `strength` after losing the rest to
    /// combat today. Returns the lost/fought arrays by division index, and the division's id.
    fn beaten(w: &mut World, owner: u16, province: u32, template: u8, strength: i32) -> (Vec<i32>, Vec<u32>, u32) {
        let mut d = aoww_core::testkit::equipment::new_division(w, CountryId(owner), province, DivisionKind::Infantry, template);
        let id = d.id;
        d.strength = strength;
        w.divisions.push(d);
        let mut lost = vec![0; w.divisions.len()];
        let mut fought = vec![u32::MAX; w.divisions.len()];
        let i = w.divisions.len() - 1;
        lost[i] = FULL - strength;
        fought[i] = province;
        (lost, fought, id)
    }

    #[test]
    fn the_winner_captures_its_share_of_the_equipment_the_loser_lost() {
        let _backdrop = aoww_core::testkit::synthetic_backdrop();
        let Some((mut w, ger, pol)) = world() else { return };
        declare_war(&mut w, CountryId(ger), CountryId(pol));
        let province = w.capital[ger as usize];
        let (lost, fought, id) = beaten(&mut w, pol, province.raw(), 0, 600);
        w.countries.country_mods[ger as usize].equipment_capture = 0.25;
        let division = *w.divisions.iter().find(|d| d.id == id).unwrap();
        let mut full_strength = division;
        full_strength.strength = FULL;
        let gone: [i64; aoww_core::sim::KINDS] = core::array::from_fn(|k| {
            aoww_core::sim::equipment_readiness::division_equipment_held(&w, &full_strength)[k]
                - aoww_core::sim::equipment_readiness::division_equipment_held(&w, &division)[k]
        });
        assert!(gone.iter().sum::<i64>() > 0);
        let (ger_before, pol_before) = (w.equipment.captured[ger as usize], w.equipment.captured[pol as usize]);
        settle_battle_capture(&mut w, &lost, &fought);
        for k in 0..aoww_core::sim::KINDS {
            assert_eq!(w.equipment.captured[ger as usize][k] - ger_before[k], gone[k] * 250 / 1000, "kind {k}");
        }
        assert_eq!(w.equipment.captured[pol as usize], pol_before, "the loser captures nothing");
    }

    #[test]
    fn nothing_is_captured_without_a_share_a_war_or_a_win() {
        let _backdrop = aoww_core::testkit::synthetic_backdrop();
        let Some((mut w, ger, pol)) = world() else { return };
        let province = w.capital[ger as usize];
        // At peace: nobody takes anything even with a share.
        w.countries.country_mods[ger as usize].equipment_capture = 0.5;
        let (lost, fought, _) = beaten(&mut w, pol, province.raw(), 0, 600);
        let before = w.equipment.captured.clone();
        settle_battle_capture(&mut w, &lost, &fought);
        assert_eq!(w.equipment.captured, before, "not at war");
        // At war but with no share (BASE_CAPTURE_EQUIPMENT_RATIO is 0): nothing.
        declare_war(&mut w, CountryId(ger), CountryId(pol));
        w.countries.country_mods[ger as usize].equipment_capture = 0.0;
        settle_battle_capture(&mut w, &lost, &fought);
        assert_eq!(w.equipment.captured, before, "no capture factor");
        // The beaten country holds the province: its own losses are nobody's gain.
        w.countries.country_mods[ger as usize].equipment_capture = 0.5;
        w.controller[province.index()] = aoww_types::CountryId(pol);
        settle_battle_capture(&mut w, &lost, &fought);
        assert_eq!(w.equipment.captured, before, "the beaten side holds the province");
        // Losses with no battle behind them are not captured.
        w.controller[province.index()] = aoww_types::CountryId(ger);
        settle_battle_capture(&mut w, &lost, &vec![u32::MAX; lost.len()]);
        assert_eq!(w.equipment.captured, before, "no battle recorded");
    }

    #[test]
    fn a_wreck_adds_only_what_it_still_held_to_what_the_battle_already_captured() {
        let _backdrop = aoww_core::testkit::synthetic_backdrop();
        let Some((mut w, ger, pol)) = world() else { return };
        declare_war(&mut w, CountryId(ger), CountryId(pol));
        let province = w.capital[ger as usize];
        w.countries.country_mods[ger as usize].equipment_capture = 0.25;
        // Beaten down to 30 of 1000: below the 50 at which a division is a wreck.
        let (lost, fought, id) = beaten(&mut w, pol, province.raw(), 0, 30);
        let before = w.equipment.captured[ger as usize];
        settle_battle_capture(&mut w, &lost, &fought);
        let after_battle = w.equipment.captured[ger as usize];
        let st = w.st.clone();
        capture_from_fallen(&mut w, &st);
        assert!(w.divisions.iter().all(|d| d.id != id), "the wreck leaves the field");
        let full = w.training_state.templates[pol as usize][0].equipment_costs_from(&w.st.unit_data);
        for k in 0..aoww_core::sim::KINDS {
            let total = w.equipment.captured[ger as usize][k] - before[k];
            let battle = after_battle[k] - before[k];
            assert!(battle > 0 || full[k] < 5, "the battle took its share of kind {k}");
            // One kit, one share: never more than a quarter of the full kit between the two.
            assert!(total <= full[k] * 250 / 1000, "kind {k}: {total} of {}", full[k]);
            assert!(total + 2 >= full[k] * 250 / 1000, "kind {k}: nothing is skipped either ({total})");
        }
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn captured_named_equipment_keeps_its_model() {
        let Some((mut w, ger, pol)) = world() else { return };
        let script = aoww_core::pdx::Script::from_block(
            &aoww_core::pdx::parse(
                r#"create_equipment_variant = {
            name = "Tracked tank" type = light_tank_chassis_1 allow_without_tech = yes
            modules = { main_armament_slot = tank_small_cannon }
        }"#,
            )
            .0,
            &Default::default(),
        );
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script, ger);
        let model = w.equipment.equipment_designs[ger as usize].last().unwrap().id;
        declare_war(&mut w, CountryId(ger), CountryId(pol));
        w.training_state.templates[ger as usize][2].tank_battalions = 255;
        let full = w.training_state.templates[ger as usize][2].equipment_costs_from(&w.st.unit_data)[3];
        let province = w.capital[ger as usize];
        w.controller[province.index()] = aoww_types::CountryId(pol);
        let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), province.raw(), DivisionKind::Armor, 2);
        let id = d.id;
        let mut lots = aoww_core::sim::equipment_inventory::EquipmentLots::default();
        lots.0.insert(model, full);
        aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
        d.strength = 600;
        w.divisions.push(d);
        let mut lost = vec![0; w.divisions.len()];
        let mut fought = vec![u32::MAX; w.divisions.len()];
        *lost.last_mut().unwrap() = 400;
        *fought.last_mut().unwrap() = province.raw();
        w.countries.country_mods[pol as usize].equipment_capture = 0.25;
        let ger_before = w.equipment.captured[ger as usize];
        settle_battle_capture(&mut w, &lost, &fought);
        let lost_lots = full - full * 600 / FULL as i64;
        assert_eq!(w.equipment.named_inventory.captured[pol as usize].count(model), lost_lots * 250 / 1000, "the model comes with it");
        assert!(w.equipment.captured[pol as usize][3] >= w.equipment.named_inventory.captured[pol as usize].count(model));
        assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
        assert_eq!(w.equipment.captured[ger as usize], ger_before, "the loser takes nothing");
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn the_capture_factors_of_ideas_traits_and_divisions_add_up() {
        let Some((mut w, ger, pol)) = world() else { return };
        declare_war(&mut w, CountryId(ger), CountryId(pol));
        // A maintenance company (+5%) in a winning division that fought, and the country's +10%.
        w.training_state.templates[ger as usize][0].support_extra |= 1 << 4;
        aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(ger));
        let province = w.capital[ger as usize];
        let holder = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), province.raw(), DivisionKind::Infantry, 0);
        w.divisions.push(holder);
        let (mut lost, mut fought, _) = beaten(&mut w, pol, province.raw(), 0, 500);
        let holder_index = w.divisions.len() - 2;
        fought[holder_index] = province.raw();
        lost.resize(w.divisions.len(), 0);
        w.countries.country_mods[ger as usize].equipment_capture = 0.10;
        let share = capture_share(
            &w.countries.country_mods,
            w.st.defines.base_capture_equipment_ratio,
            ger,
            Some(&(support_of(&w, &w.divisions[holder_index]).equipment_capture, 1)),
        );
        assert_eq!(share, 150, "5% from the company and 10% from the country");
        let before = w.equipment.captured[ger as usize];
        settle_battle_capture(&mut w, &lost, &fought);
        let full = w.training_state.templates[pol as usize][0].equipment_costs_from(&w.st.unit_data);
        for k in 0..aoww_core::sim::KINDS {
            let gone = full[k] - full[k] * 500 / FULL as i64;
            assert_eq!(w.equipment.captured[ger as usize][k] - before[k], gone * 150 / 1000, "kind {k}");
        }
        // Leader traits and national spirits reach the country through `CountryMods`.
        let mut mods = aoww_core::modifiers::CountryMods::default();
        mods.add("equipment_capture_factor", 0.02);
        mods.add("equipment_capture", 0.03);
        assert!((mods.equipment_capture - 0.05).abs() < 1e-6);
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn a_real_day_of_fighting_gives_only_the_winner_captures_and_is_the_same_on_any_thread_count() {
        let Some((mut one, ger, pol)) = world() else { return };
        declare_war(&mut one, CountryId(ger), CountryId(pol));
        let (at, to) = one
            .controller
            .iter()
            .enumerate()
            .filter(|&(_, &c)| c == ger)
            .find_map(|(p, _)| {
                one.st
                    .map
                    .neighbors(p)
                    .iter()
                    .find(|&&q| one.controller[q as usize] == pol && one.st.land[q as usize])
                    .map(|&q| (p as u32, q))
            })
            .unwrap();
        // Eight German divisions attack one Polish one: more than the frontage takes at once.
        let ids: Vec<usize> =
            (0..one.divisions.len()).filter(|&i| one.divisions[i].owner == ger && one.divisions[i].strength > 0).take(8).collect();
        for &i in &ids {
            one.divisions[i].loc = at;
            one.divisions[i].next = to;
            one.divisions[i].manual = true;
            one.divisions[i].org = FULL;
        }
        let mut defender = aoww_core::testkit::equipment::new_division(&mut one, CountryId(pol), to, DivisionKind::Infantry, 0);
        defender.exp = 5000;
        one.divisions.push(defender);
        one.countries.country_mods[ger as usize].equipment_capture = 0.5;
        one.countries.country_mods[pol as usize].equipment_capture = 0.5;
        aoww_core::testkit::steps::rebuild_front(&mut one);
        let mut eight = one.clone();
        for (threads, w) in [(1usize, &mut one), (8, &mut eight)] {
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                let before = (w.equipment.captured[ger as usize], w.equipment.captured[pol as usize]);
                aoww_core::testkit::steps::hours(w);
                let winner = w.controller[to as usize];
                let total = |c: [i64; aoww_core::sim::KINDS]| c.iter().sum::<i64>();
                if winner == ger {
                    assert_eq!(w.equipment.captured[pol as usize], before.1, "the beaten defender captures nothing");
                    assert!(total(w.equipment.captured[ger as usize]) > total(before.0), "the winner took equipment");
                } else if winner == pol {
                    assert_eq!(w.equipment.captured[ger as usize], before.0, "the repelled attackers capture nothing");
                    assert!(total(w.equipment.captured[pol as usize]) > total(before.1), "the winner took equipment");
                } else {
                    panic!("somebody holds the province");
                }
            });
        }
        assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight), "one thread and eight agree");
        assert_eq!(one.army_command.front_line, eight.army_command.front_line);
    }
}
