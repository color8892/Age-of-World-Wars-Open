#[cfg(test)]
mod script_factory_tests {
    use crate::sim::EquipmentType;
    use crate::sim::FULL;
    use crate::sim::ProductionLine;
    use crate::sim::WarMode;
    use crate::sim::res;
    use aoww_core::testkit::scenarios::energy_report;
    use aoww_core::testkit::scenarios::resource_need;

    #[test]
    fn economic_factory_reward_feeds_real_daily_inventory_output() {
        let (mut baseline, _) = crate::testkit::production_world(WarMode::None);
        baseline.buildings.state_mil.fill(0);
        baseline.buildings.state_civ.fill(0);
        baseline.buildings.state_dock.fill(0);
        baseline.buildings.offsite_buildings.fill([0; 3]);
        baseline.production.production_lines.iter_mut().for_each(Vec::clear);
        baseline.state_grid.state_eff.fill(FULL);
        baseline.commerce.trade.res_shortage.fill([0.0; res::N]);
        for state in &mut baseline.resources.state_resources {
            state[res::COAL] = 100_000;
        }
        let mut rewarded = baseline.clone();
        let id = rewarded.st.states[0].id;
        let script = crate::pdx::Script::from_block(
            &crate::pdx::parse(&format!("{id} = {{ set_building_level = {{ type = arms_factory level = 20 instant_build = yes }} }}")).0,
            &Default::default(),
        );
        let actor = crate::sim::world_map_state::state_holder(&rewarded, 0);
        crate::script::effect_dispatch::run_effects(&mut rewarded, &script, actor);
        assert_eq!(energy_report(&baseline, actor as usize).factories, 0);
        assert_eq!(energy_report(&rewarded, actor as usize).factories, 20);
        assert!(energy_report(&rewarded, actor as usize).demand > rewarded.st.defines.base_country_energy);
        for state in [&mut baseline, &mut rewarded] {
            state.production.production_lines[actor as usize].push(ProductionLine {
                id: 1,
                equipment_type: EquipmentType::InfantryWeapons,
                factories: 20,
                efficiency: 800,
                progress: 0,
                penalty: 0,
                design_id: 0,
                remaining: None,
            });
        }
        aoww_core::testkit::scenarios::production(&mut baseline);
        aoww_core::testkit::scenarios::production(&mut rewarded);
        assert!(rewarded.equipment.stockpiles[actor as usize][0] > baseline.equipment.stockpiles[actor as usize][0]);
        assert!(resource_need(&rewarded)[actor as usize][res::COAL] > resource_need(&baseline)[actor as usize][res::COAL]);
    }
}
