#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    use aoww_core::sim::AirWingType;
    use aoww_core::sim::Command;
    use aoww_core::sim::CountryId;
    use aoww_core::sim::EquipmentType;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::World;
    use aoww_core::sim::carrier_aircraft::carrier_reinforcement_blocked;
    use aoww_core::testkit::scenarios::aircraft_wing_base;
    use aoww_core::testkit::scenarios::aircraft_wing_batches;
    use aoww_core::testkit::scenarios::carrier_model_capable;
    use aoww_core::testkit::scenarios::is_air_base_of;
    use aoww_core::testkit::scenarios::native_aircraft_wing_size;
    use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
    use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
    use aoww_core::testkit::steps::assign_aircraft_models;
    use aoww_core::testkit::steps::change_named_aircraft_stock;
    use aoww_core::testkit::steps::new_wing;
    use aoww_core::units_data::AirWingBase;
    use std::collections::BTreeMap;
    use std::sync::Arc;
    fn equal_size_units() -> (World, u32, u32, u32) {
        let (mut w, unit, _, _) = aoww_core::testkit::carrier_raid_world();
        let wing = unit.id;
        let original =
            aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap()).into_iter().find_map(|(m, _)| m).unwrap();
        let st = Arc::make_mut(&mut w.st);
        let cat = Arc::make_mut(&mut st.aircraft_catalog).as_mut().unwrap();
        let mut frame = cat.airframes["test_plane"].clone();
        frame.id = "other_plane".into();
        cat.airframes.insert(frame.id.clone(), frame);
        Arc::make_mut(&mut st.tech).techs[0].enables.push("other_plane".into());
        for (name, model) in [("test_fighter", "test_plane"), ("other_fighter", "other_plane")] {
            let source = format!("type=fighter need={{{model}=1}} land_air_wing_size=100 carrier_air_wing_size=10");
            let block = aoww_core::pdx::parse(&source).0;
            Arc::make_mut(&mut st.unit_data).air_wings.record(name, &block);
        }
        let (other, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
            &mut w,
            CountryId(0),
            "other_plane",
            "Other unit",
            &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
        )
        .unwrap();
        aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(0), "other_plane", "Other unit", 10)
            .unwrap();
        (w, wing, original, other)
    }
    #[test]
    fn native_equal_size_distinct_units_refuse_new_mixing_atomically() {
        let (mut w, wing, first, second) = equal_size_units();
        let before = aoww_core::sim::world_day::checksum(&w);
        let book = w.air.air_service.aircraft_service.snapshot();
        assert_eq!(native_aircraft_wing_size(&w, first, AirWingBase::Carrier), Ok(Some(10)));
        assert_eq!(native_aircraft_wing_size(&w, second, AirWingBase::Carrier), Ok(Some(10)));
        let e = assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(first), 5), (Some(second), 5)]).unwrap_err();
        assert!(e.to_string().contains("mixed native air units"), "{e}");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert_eq!(w.air.air_service.aircraft_service.snapshot(), book);
        assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(second), 10)]).unwrap();
        assert_eq!(
            aoww_core::sim::air_wing_sizes::air_wing_native_spec(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap())
                .unwrap()
                .unwrap()
                .unit,
            "other_fighter"
        );
    }
    #[test]
    fn native_same_size_different_units_do_not_consume_each_others_land_reserve() {
        let (mut w, wing, first, second) = equal_size_units();
        let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state;
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: wing, new_base_state: base })],
        );
        w.day = 3;
        reconcile_carrier_air_wings(&mut w);
        assert!(!carrier_reinforcement_blocked(&w, wing));
        let other = new_wing(&mut w, CountryId(0), base, AirWingType::Fighter, 1);
        w.air.wings.push(other);
        assign_aircraft_models(&mut w, CountryId(0), other.id, &[(Some(second), 1)]).unwrap();
        reinforce_wings_and_fleets(&mut w);
        assert_eq!(aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap()), vec![(Some(first), 10)]);
        assert_eq!(aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == other.id).unwrap()), vec![(Some(second), 6)]);
        assert_eq!(w.air.air_service.aircraft_service.named_stock(0, second), 4);
        assert_eq!(w.pools.fighters[0], 20);
    }
    #[test]
    fn native_known_unit_does_not_consume_anonymous_or_unverifiable_reserve() {
        let (mut w, wing, first, second) = equal_size_units();
        let base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state;
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: wing, new_base_state: base })],
        );
        w.day = 3;
        reconcile_carrier_air_wings(&mut w);
        w.air.air_service.aircraft_design_profiles.retain(|p| p.design != second);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).aircraft_catalog)
            .as_mut()
            .unwrap()
            .airframes
            .get_mut("other_plane")
            .unwrap()
            .stats
            .insert("type_override".into(), "fixed_main_weapon_slot".into());
        assert!(aoww_core::sim::air_wing_sizes::native_aircraft_unit_spec(&w, second, AirWingBase::Land).unwrap().is_none());
        w.pools.fighters[0] += 5;
        let total = w.pools.fighters[0];
        reinforce_wings_and_fleets(&mut w);
        assert_eq!(aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap()), vec![(Some(first), 10)]);
        assert_eq!(w.air.air_service.aircraft_service.named_stock(0, second), 10);
        assert_eq!(w.pools.fighters[0], total);
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(first), 5), (Some(second), 5)]).is_err());
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    #[test]
    fn ai_forms_one_wing_a_day_from_a_full_wing_of_reserve_aircraft() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).wing_size = 10;
        let base = (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(0))).unwrap();
        w.pools.fighters[0] += 25;
        let owned = w.air.wings.len();
        let mine = |w: &aoww_core::sim::World| w.air.wings.iter().skip(owned).filter(|a| a.owner == 0).map(|a| a.count).collect::<Vec<_>>();
        for _ in 0..3 {
            aoww_core::sim::test_planners::ai_form_air_wings(&mut w);
        }
        assert_eq!(mine(&w), [10, 10], "the odd five planes stay in reserve");
        assert!(w.air.wings.iter().skip(owned).filter(|a| a.owner == 0).all(|a| is_air_base_of(&w, a.base_state as usize, CountryId(0))));

        // A base with no room for another wing is not used, and a player keeps their reserve.
        w.pools.fighters[0] += 20;
        w.buildings.state_air_base.fill(0);
        aoww_core::sim::test_planners::ai_form_air_wings(&mut w);
        assert_eq!(mine(&w).len(), 2);
        w.buildings.state_air_base[base] = 10;
        w.session.human_country = Some(0);
        aoww_core::sim::test_planners::ai_form_air_wings(&mut w);
        assert_eq!(mine(&w).len(), 2);
    }

    #[test]
    fn ai_forms_transport_wings_and_airlifts_supply_to_the_zone_where_divisions_lack_it() {
        use aoww_core::sim::AirMission;
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).wing_size = 10;
        w.pools.transports[0] += 12;
        aoww_core::sim::test_planners::ai_form_air_wings(&mut w);
        let wing = w.air.wings.iter().find(|a| a.owner == 0 && a.wing_type == AirWingType::Transport).expect("a transport wing").id;
        let mission = |w: &aoww_core::sim::World| {
            let a = w.air.wings.iter().find(|a| a.id == wing).unwrap();
            (a.mission, a.target_zone)
        };
        // Peace: nothing to airlift.
        aoww_core::sim::test_planners::ai_air_supply(&mut w);
        assert_eq!(mission(&w).0, AirMission::None);
        // At war, a division of theirs short of supply: the wing flies there.
        w.wars.declare(0, 1);
        let d = w.divisions.iter().position(|d| d.owner == 0).unwrap();
        w.divisions[d].supply_lack = 800;
        w.divisions[d].strength = aoww_core::sim::FULL;
        let zone = w.st.prov_air_zone[w.divisions[d].loc as usize];
        w.experience.command_power[0] = 10_000;
        aoww_core::sim::test_planners::ai_air_supply(&mut w);
        assert_eq!(mission(&w), (AirMission::AirSupply, Some(zone)));
        // Supplied again: the wing goes back to standing by.
        w.divisions[d].supply_lack = 0;
        aoww_core::sim::test_planners::ai_air_supply(&mut w);
        assert_eq!(mission(&w).0, AirMission::None);
        // A player keeps their own orders.
        w.divisions[d].supply_lack = 800;
        w.session.human_country = Some(0);
        aoww_core::sim::test_planners::ai_air_supply(&mut w);
        assert_eq!(mission(&w).0, AirMission::None);
    }

    #[test]
    fn ai_trains_wings_and_divisions_in_peace_until_the_cap_and_then_stands_down() {
        use aoww_core::sim::AirMission;
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).wing_size = 10;
        let base = (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(0))).unwrap() as u16;
        w.pools.fighters[0] += 10;
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DeployAirWing {
                owner: CountryId(0),
                base_state: base,
                wing_type: AirWingType::Fighter,
                count: 10,
            })],
        );
        let wing = w.air.wings.iter().rposition(|a| a.owner == 0).unwrap();
        let id = w.air.wings[wing].id;
        let exp_cap = {
            let d = &w.st.defines;
            (d.unit_exp_levels[d.training_max_level as usize] * 10_000.0 - 1.0) as u16
        };
        for d in w.divisions.iter_mut().filter(|d| d.owner.raw() == 0) {
            d.exp = 0;
            d.strength = aoww_core::sim::FULL;
        }
        w.pools.fuel[0] = w.pools.max_fuel[0].max(1_000);
        w.pools.max_fuel[0] = w.pools.fuel[0];
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(0), name: "Mine".into() })],
        );
        let mine = w.army_command.armies.last().unwrap().id;
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        assert_eq!(w.air.wings[wing].mission, AirMission::Training, "a fresh wing trains in peace");
        let next_id = w.army_command.next_army_id;
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        assert_eq!(w.army_command.next_army_id, next_id, "the exercise army is kept, not rebuilt every day");
        let exercising = w.army_command.armies.iter().filter(|a| a.owner == 0 && a.exercising).count();
        assert_eq!(exercising, 1, "the country's idle divisions form one exercise army");
        assert!(w.army_command.armies.iter().any(|a| a.id == mine && !a.exercising), "another army of the country is left alone");
        assert!(w.army_command.armies.iter().all(|a| a.owner != 0 || a.id == mine || !a.divisions.is_empty()));

        // At the cap both stop: the wing stands by and the army is disbanded.
        w.air.wing_experience.push(aoww_world::state::raids::WingExperience { wing: id, xp: 10_000 });
        w.air.wing_experience.sort_by_key(|x| x.wing);
        for d in w.divisions.iter_mut().filter(|d| d.owner.raw() == 0) {
            d.exp = exp_cap;
        }
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        assert_eq!(w.air.wings[wing].mission, AirMission::None);
        assert!(w.army_command.armies.iter().all(|a| a.owner != 0 || a.id == mine), "divisions at the cap leave the exercise");
        assert!(w.divisions.iter().filter(|d| d.owner.raw() == 0).all(|d| d.army == aoww_core::sim::NONE && !d.manual));
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        assert!(w.army_command.armies.iter().all(|a| a.owner != 0 || a.id == mine), "trained divisions are not drafted again");

        // One division at the cap leaves alone; the others go on exercising in the same army.
        let first = w.divisions.iter().position(|d| d.owner.raw() == 0).unwrap();
        for d in w.divisions.iter_mut().filter(|d| d.owner.raw() == 0) {
            d.exp = 0;
        }
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        let army = w.army_command.armies.iter().find(|a| a.owner == 0 && a.exercising).unwrap().id;
        let next_id = w.army_command.next_army_id;
        w.divisions[first].exp = exp_cap;
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        let members = &w.army_command.armies.iter().find(|a| a.id == army).unwrap().divisions;
        assert!(!members.contains(&w.divisions[first].id) && !members.is_empty());
        assert!(!w.divisions[first].manual && w.divisions[first].army == aoww_core::sim::NONE);
        assert_eq!(w.army_command.next_army_id, next_id);

        // A war ends it: the divisions go back to the AI.
        w.pools.fuel[0] = 0;
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        assert!(w.army_command.armies.iter().all(|a| a.owner != 0 || a.id == mine));
        assert!(w.divisions.iter().filter(|d| d.owner.raw() == 0).all(|d| !d.manual));

        // A player keeps their own orders.
        w.session.human_country = Some(0);
        w.air.wing_experience.clear();
        aoww_core::sim::test_planners::ai_peace_training(&mut w);
        assert_eq!(w.air.wings[wing].mission, AirMission::None);
    }

    #[test]
    fn global_air_wing_maximum_bounds_new_deployment_and_effective_native_capacity() {
        let (mut w, _) = aoww_core::testkit::world(WarMode::None);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_max_size = 3;
        w.pools.fighters[0] += 3;
        let base = (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(0))).unwrap() as u16;
        let before = aoww_core::sim::world_day::checksum(&w);
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DeployAirWing {
                owner: CountryId(0),
                base_state: base,
                wing_type: AirWingType::Fighter,
                count: 4,
            })],
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert!(aoww_core::sim::air_wing_sizes::air_deploy_count_check(&w, 0).is_err());
        let n = w.air.wings.len();
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DeployAirWing {
                owner: CountryId(0),
                base_state: base,
                wing_type: AirWingType::Fighter,
                count: 3,
            })],
        );
        assert_eq!(w.air.wings.len(), n + 1);
        assert_eq!(w.air.wings[n].count, 3);
        let (mut w, _, first, _) = equal_size_units();
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_max_size = 7;
        assert_eq!(native_aircraft_wing_size(&w, first, AirWingBase::Land), Ok(Some(7)));
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual native carrier and land equipment")]
    fn native_carrier_fighter_stock_never_refills_a_different_land_unit_with_equal_size() {
        let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native source required");
        let owner = data.tag("USA").unwrap();
        assert_eq!(aoww_core::sim::air_navy::reserves(&w)[owner as usize].fighters, 0, "frozen source starts without fighter reserve");
        let carrier = w
            .air
            .wings
            .iter()
            .find(|a| {
                a.owner == owner
                    && a.wing_type == AirWingType::Fighter
                    && aoww_core::sim::carrier_aircraft::is_carrier_air_wing(&w, a.id)
                    && a.count < 10
            })
            .copied()
            .unwrap();
        let model = aircraft_wing_batches(&w, &carrier)[0].0.unwrap();
        assert!(carrier_model_capable(&w, model));
        let land: Vec<_> = w
            .air
            .wings
            .iter()
            .filter(|a| {
                a.owner == owner
                    && a.wing_type == AirWingType::Fighter
                    && !aoww_core::sim::carrier_aircraft::is_carrier_air_wing(&w, a.id)
                    && aircraft_wing_batches(&w, a).iter().all(|(m, _)| m.is_some_and(|id| !carrier_model_capable(&w, id)))
            })
            .map(|a| (a.id, aircraft_wing_batches(&w, a)))
            .collect();
        assert!(!land.is_empty());
        let count_model = |w: &World| {
            w.air
                .air_service
                .aircraft_service
                .snapshot()
                .wings
                .iter()
                .filter(|a| a.owner == owner)
                .flat_map(|a| &a.batches)
                .filter(|(id, _)| *id == Some(model))
                .map(|(_, n)| *n as u64)
                .sum::<u64>()
        };
        let before = count_model(&w);
        let owned = w.pools.fighters[owner as usize];
        change_named_aircraft_stock(&mut w, CountryId(owner), model, EquipmentType::Fighter, 1).unwrap();
        reinforce_wings_and_fleets(&mut w);
        for (id, batches) in land {
            assert_eq!(
                aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == id).unwrap()),
                batches,
                "ordinary land fighter unit cannot consume CV stock"
            );
        }
        assert_eq!(count_model(&w), before + 1);
        assert_eq!(w.air.air_service.aircraft_service.named_stock(owner, model), 0);
        assert_eq!(w.pools.fighters[owner as usize], owned + 1);
    }
    fn sizing(w: &mut World, land: u32, carrier: u32) {
        let source = format!(
            "type=fighter need={{test_plane=1}} land_air_wing_size={land} carrier_air_wing_size={carrier} mega_carrier_air_wing_size=2 submarine_carrier_air_wing_size=1"
        );
        let block = aoww_core::pdx::parse(&source).0;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("test_fighter", &block);
    }
    #[test]
    fn native_wing_size_carrier_admission_refuses_oversize_without_receipts_or_plane_loss() {
        let (mut w, wing, _, ship) = aoww_core::testkit::carrier::fixture();
        sizing(&mut w, 100, 3);
        let before = aoww_core::sim::world_day::checksum(&w);
        let stock = w.air.air_service.aircraft_service.snapshot();
        let e = aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap_err();
        assert!(e.to_string().contains("native carrier wing size"), "{e}");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert_eq!(w.air.air_service.aircraft_service.snapshot(), stock);
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), None);
    }
    #[test]
    fn native_wing_size_model_reassignment_is_atomic_and_overstrength_legacy_wings_do_not_grow() {
        let (mut w, wing, model, _) = aoww_core::testkit::carrier::fixture();
        sizing(&mut w, 3, 3);
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(model), 10)])
                .unwrap_err()
                .to_string()
                .contains("native air wing size")
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 10).unwrap();
        let n = w.air.wings.iter().find(|a| a.id == wing).unwrap().count;
        reinforce_wings_and_fleets(&mut w);
        assert_eq!(w.air.wings.iter().find(|a| a.id == wing).unwrap().count, n);
        assert_eq!(n, 10);
        let a = *w.air.wings.iter().find(|a| a.id == wing).unwrap();
        let small = new_wing(&mut w, CountryId(0), a.base_state, a.wing_type, 2);
        w.air.wings.push(small);
        assign_aircraft_models(&mut w, CountryId(0), small.id, &[(Some(model), 2)]).unwrap();
        reinforce_wings_and_fleets(&mut w);
        assert_eq!(w.air.wings.iter().find(|w| w.id == small.id).unwrap().count, 3);
    }
    #[test]
    fn native_wing_platform_uses_fitted_inherited_mega_flag_and_actual_submarine_role() {
        use aoww_core::naval_ship_catalog::ModuleDef;
        use aoww_core::naval_ship_catalog::ShipRole;
        let (mut w, _, model, ship) = aoww_core::testkit::carrier::fixture();
        sizing(&mut w, 100, 10);
        assert_eq!(aircraft_wing_base(&w, Some(ship)), Ok(AirWingBase::Carrier));
        let cat = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
        cat.modules
            .insert("mega_parent".into(), ModuleDef { name: "mega_parent".into(), mega_carrier: Some("yes".into()), ..Default::default() });
        cat.modules
            .insert("deck_child".into(), ModuleDef { name: "deck_child".into(), parent: Some("mega_parent".into()), ..Default::default() });
        cat.hulls.get_mut("test_carrier").unwrap().default_modules.insert("deck".into(), "deck_child".into());
        assert_eq!(aircraft_wing_base(&w, Some(ship)), Ok(AirWingBase::MegaCarrier));
        assert_eq!(native_aircraft_wing_size(&w, model, AirWingBase::MegaCarrier), Ok(Some(2)));
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).modules.get_mut("deck_child").unwrap().mega_carrier = Some("no".into());
        assert_eq!(aircraft_wing_base(&w, Some(ship)), Ok(AirWingBase::Carrier));
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).modules.get_mut("deck_child").unwrap().mega_carrier = Some("bad".into());
        assert!(aircraft_wing_base(&w, Some(ship)).is_err());
        let cat = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
        let mut hull = cat.hulls["test_carrier"].clone();
        hull.name = "test_submarine".into();
        hull.ship_kind = Some("submarine".into());
        hull.default_modules.clear();
        cat.hulls.insert(hull.name.clone(), hull);
        let sub = w
            .naval
            .runtime
            .register(aoww_core::naval_ship_runtime::ShipDraft {
                owner: 0,
                class: "submarine".into(),
                role: ShipRole::Submarine,
                hull: "test_submarine".into(),
                variant: None,
                name: "Sizing source".into(),
                fleet: None,
                home_port: None,
                hp: 1.0,
                hp_max: 1.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap()
            .0;
        assert_eq!(aircraft_wing_base(&w, Some(sub)), Ok(AirWingBase::SubmarineCarrier));
    }
    #[test]
    fn native_wing_refill_shares_only_compatible_models_without_rolling_back_other_wings() {
        let (mut w, big, model, _) = aoww_core::testkit::carrier::fixture();
        sizing(&mut w, 100, 10);
        let st = Arc::make_mut(&mut w.st);
        let catalog = Arc::make_mut(&mut st.aircraft_catalog).as_mut().unwrap();
        let mut frame = catalog.airframes["test_plane"].clone();
        frame.id = "other_plane".into();
        catalog.airframes.insert(frame.id.clone(), frame);
        Arc::make_mut(&mut st.tech).techs[0].enables.push("other_plane".into());
        let text = "type=fighter need={other_plane=1} land_air_wing_size=3 carrier_air_wing_size=3";
        Arc::make_mut(&mut st.unit_data).air_wings.record("other_fighter", &aoww_core::pdx::parse(text).0);
        let (other, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
            &mut w,
            CountryId(0),
            "other_plane",
            "Small unit",
            &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
        )
        .unwrap();
        change_named_aircraft_stock(&mut w, CountryId(0), other, EquipmentType::Fighter, 5).unwrap();
        change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 1).unwrap();
        let old = *w.air.wings.iter().find(|a| a.id == big).unwrap();
        let small = new_wing(&mut w, CountryId(0), old.base_state, AirWingType::Fighter, 1);
        w.air.wings.push(small);
        assign_aircraft_models(&mut w, CountryId(0), small.id, &[(Some(other), 1)]).unwrap();
        reinforce_wings_and_fleets(&mut w);
        assert_eq!(aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == big).unwrap()), vec![(Some(model), 11)]);
        assert_eq!(aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == small.id).unwrap()), vec![(Some(other), 3)]);
        assert_eq!(w.air.air_service.aircraft_service.named_stock(0, other), 2);
        assert_eq!(w.pools.fighters[0], 16);
        let before = aoww_core::sim::world_day::checksum(&w);
        reinforce_wings_and_fleets(&mut w);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "incompatible reserve must remain physical stock");
    }
}
