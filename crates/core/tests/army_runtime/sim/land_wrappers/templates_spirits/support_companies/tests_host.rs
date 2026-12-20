#[cfg(test)]
mod tests {
    use crate::sim::Command;
    use crate::sim::CountryId;
    use crate::sim::DivisionTemplate;
    use crate::sim::WarMode;
    use crate::sim::World;
    use crate::sim::equipment_slot;
    use crate::sim::template_combat;

    fn with(extra: &[&str]) -> DivisionTemplate {
        let mut t = DivisionTemplate::standard_infantry();
        for name in extra {
            let i = DivisionTemplate::EXTRA_SUPPORT.iter().position(|n| n == name).unwrap();
            t.support_extra |= 1 << i;
        }
        t
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn each_company_adds_the_manpower_equipment_and_training_the_game_files_give_it() {
        let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
        let units = &w.st.unit_data;
        let base = with(&[]);
        let (base_mp, base_eq, base_days) = (base.manpower_cost_from(units), base.equipment_costs_from(units), base.training_days(units));
        for name in DivisionTemplate::EXTRA_SUPPORT {
            let unit = units.get(name).unwrap_or_else(|| panic!("{name} is in common/units"));
            let t = with(&[name]);
            assert_eq!(t.manpower_cost_from(units), base_mp + unit.manpower as i64, "{name} manpower");
            let mut expected = base_eq;
            for (equipment, &amount) in &unit.need {
                if let Some(kind) = equipment_slot(equipment) {
                    expected[kind] += amount as i64;
                }
            }
            assert_eq!(t.equipment_costs_from(units), expected, "{name} equipment");
            assert!(t.training_days(units) >= base_days, "{name} cannot shorten training");
            assert!(t.sub_units().iter().any(|&(n, c)| n == name && c == 1));
        }
        assert_eq!(with(&["anti_tank"]).equipment_costs_from(units)[5], base_eq[5] + 24);
        assert_eq!(with(&["rocket_artillery"]).equipment_costs_from(units)[7], base_eq[7] + 12);
        let all = with(&DivisionTemplate::EXTRA_SUPPORT);
        let sum: i64 = DivisionTemplate::EXTRA_SUPPORT.iter().map(|n| units.get(n).unwrap().manpower as i64).sum();
        assert_eq!(all.manpower_cost_from(units), base_mp + sum);
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn a_company_changes_the_divisions_combat_numbers_and_costs_xp_to_add() {
        let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
        let ger = data.tag("GER").unwrap();
        let plain = w.countries.template_combat[ger as usize][0].expect("combat numbers for the infantry template");
        let mut t = w.training_state.templates[ger as usize][0].clone();
        t.support_extra |= 0b11;
        w.training_state.templates[ger as usize].push(t.clone());
        aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, ger);
        let with = w.countries.template_combat[ger as usize].last().copied().flatten().expect("combat numbers");
        assert_eq!(with.profile.width.to_bits(), plain.profile.width.to_bits(), "anti-tank and anti-air files have combat_width = 0");
        assert!(with.profile.supply > plain.profile.supply, "they use supply");
        let cost = w.training_state.templates[ger as usize][0].change_xp_cost(&t, &w.st.defines);
        assert_eq!(cost, 2 * w.st.defines.division_support_cost_xp);
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn starting_templates_take_the_support_companies_their_files_name() {
        let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
        let with_extras = w.training_state.templates.iter().flatten().filter(|t| t.support_extra != 0).count();
        assert!(with_extras > 0, "the 1936 armies use military police, signal and anti-tank companies");
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn a_logistics_company_lowers_the_divisions_supply_use_by_its_factor() {
        let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
        let units = &w.st.unit_data;
        let supply = |t: &DivisionTemplate| {
            template_combat(t, &crate::equipment::Stats::default(), units, |_| crate::equipment::Stats::default()).unwrap().profile.supply
        };
        let plain = supply(&with(&[]));
        let logistics = supply(&with(&["logistics_company"]));
        let factor = units.get("logistics_company").unwrap().supply_factor;
        assert_eq!(factor, -0.1, "supply_consumption_factor in common/units/logistics.txt");
        assert_eq!(units.get("logistics_company").unwrap().supply_consumption, 0.0, "it names no supply_consumption of its own");
        assert!((logistics - plain * (1.0 + factor)).abs() < 1e-5, "{plain} -> {logistics}");
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn completing_logistics_technologies_reduces_supply_only_for_templates_with_the_company() {
        let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
        let ger = data.tag("GER").unwrap();
        let c = ger as usize;
        w.research.researched[c].fill(false);
        w.research.doctrines.grand_doctrines[c].clear();
        w.research.doctrines.doctrine_progress[c].clear();
        w.research.research_slots.fill(0);
        w.research.research_slots[c] = 1;
        w.research.tech_manual[c] = true;
        w.training_state.templates[c] = vec![with(&[]), with(&["logistics_company"])];
        aoww_core::sim::test_runtime::refresh_template_combat_of(&mut w, ger);
        let supply = |w: &World, index: usize| w.countries.template_combat[c][index].unwrap().profile.supply;
        let plain = supply(&w, 0);
        assert!((supply(&w, 1) - plain * 0.9).abs() < 1e-5, "base logistics reduces supply by 10%");
        let mut previous = supply(&w, 1);
        for (id, reduction) in [("tech_logistics_company2", 0.2), ("tech_logistics_company3", 0.3), ("tech_logistics_company4", 0.4)] {
            let idx = w.st.tech.index(id).expect("original logistics technology");
            let modifier = w.st.tech.get(idx).unwrap().sub_unit_modifiers["logistics_company"];
            assert_eq!(modifier.supply_factor, -0.1, "{id} adds ten percentage points");
            assert_eq!(modifier.supply_consumption, 0.0, "{id} changes division supply, not the company's own use");
            w.research.current_research[c] = vec![Some((idx, 0, 1))];
            aoww_core::testkit::scenarios::research(&mut w);
            assert!(w.research.researched[c][idx as usize]);
            let upgraded = supply(&w, 1);
            assert!((upgraded - plain * (1.0 - reduction)).abs() < 1e-5, "{id}: {plain} -> {upgraded}");
            assert!(upgraded < previous, "{id} must improve on the previous level");
            assert!((supply(&w, 0) - plain).abs() < 1e-5, "{id} must not reduce supply without a logistics company");
            previous = upgraded;
        }
    }

    #[test]
    fn a_template_takes_at_most_the_five_support_slots() {
        let _backdrop = crate::testkit::synthetic_backdrop();
        let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
        let ger = data.tag("GER").unwrap();
        w.research.researched[ger as usize].fill(true);
        w.experience.army_experience[ger as usize] = 50_000;
        let mut t = DivisionTemplate::standard_infantry();
        t.name = "too much support".into();
        t.support_artillery = true;
        t.engineer = true;
        t.recon = true;
        t.support_extra = 0xff;
        assert_eq!(t.support_slots_used(), 11);
        let n = w.training_state.templates[ger as usize].len();
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: t.clone() }),
        );
        assert_eq!(w.training_state.templates[ger as usize].len(), n, "11 support companies do not fit");
        t.support_artillery = false;
        t.engineer = false;
        t.recon = false;
        t.support_extra = 0b1_1111;
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: t.clone() }),
        );
        assert_eq!(w.training_state.templates[ger as usize].len(), n + 1, "five do");
        let mut more = w.training_state.templates[ger as usize][n].clone();
        more.support_extra = 0b11_1111;
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: n as u8, template: more }),
        );
        assert_eq!(w.training_state.templates[ger as usize][n].support_extra, 0b1_1111, "an edit past five is refused too");
    }
}
