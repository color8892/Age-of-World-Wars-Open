use aoww_core::testkit::scenarios::capture_from_fallen;
use aoww_core::testkit::scenarios::controller_occupation_penalties;
use aoww_core::testkit::scenarios::settle_battle_capture;
// Included in sim::tests, reusing the real battle helpers and issued-equipment fixture.
fn direct_combat_effect(w: &mut World, state: usize, body: &str) {
    let source = crate::pdx::Script::from_block(
        &crate::pdx::parse(&format!("{}={{add_state_modifier={{modifier={{{body}}}}}}}", w.st.states[state].id)).0,
        &Default::default(),
    );
    crate::script::effect_dispatch::run_effects(w, &source, crate::sim::world_map_state::state_holder(w, state));
}
fn direct_combat_losses(w: &World, p: usize, sea: bool) -> Vec<i32> {
    let n = w.controller.len();
    let mut start = vec![0; n + 1];
    let mut list = vec![0; w.divisions.len()];
    let mut fill = vec![0; n + 1];
    index_divisions(&w.divisions, &mut start, &mut list, &mut fill);
    let mut org = vec![0; w.divisions.len()];
    let mut strength = vec![0; w.divisions.len()];
    let named = aoww_core::sim::test_runtime::named_division_combat(w);
    let forts = direct_state_fort_effectiveness(w);
    let at_sea = w.divisions.iter().map(|d| sea && d.owner != w.controller[p]).collect::<Vec<_>>();
    let arrivals = at_sea.iter().enumerate().filter(|(_, sea)| **sea).map(|(i, _)| (i, p as u32)).collect::<Vec<_>>();
    let view = View {
        st: &w.st,
        wars: &w.wars,
        controller: &w.controller,
        prov_def: &w.combat.prov_def,
        soft_attack: &w.research.tech_soft_attack,
        defense: &w.research.tech_defense,
        cas: &w.pools.cas,
        weather: &w.state_grid.weather,
        land_forts: &w.buildings.land_forts,
        coastal_forts: &w.buildings.coastal_forts,
        prov_entrench: &w.combat.prov_entrench,
        zone_air_superiority: &[],
        air_wings: &[],
    };
    let bt = BattleView {
        peace_credit: None,
        intel_credit: None,
        targeted_combat: &[],
        extras: combat::CombatExtras { fort_effectiveness: &forts, ..Default::default() },
        active_ciphers: &[],
        paradrops: &[],
        day: 0,
        landings: &[],
        hour: 0,
        divisions: &w.divisions,
        div_start: &start,
        div_list: &list,
        tc: &w.countries.template_combat,
        named_combat: &named,
        orders: &w.combat.order_fields,
        dmg_org: aoww_core::testkit::atomic_slices::atomic_i32(&mut org),
        dmg_str: aoww_core::testkit::atomic_slices::atomic_i32(&mut strength),
        reserve: None,
    };
    aoww_core::sim::test_runtime::battle_one_with_sea(&view, &bt, p, 0, &arrivals, &at_sea);
    strength
}
fn direct_combat_damage(w: &World, p: usize, sea: bool) -> i64 {
    let losses = direct_combat_losses(w, p, sea);
    w.divisions
        .iter()
        .enumerate()
        .filter(|(_, d)| d.loc as usize == p && d.owner == w.controller[p])
        .map(|(i, _)| i64::from(losses[i]))
        .sum()
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "actual native issued models and battle consumer required")]
fn direct_state_forts_change_actual_issued_battle_hour_damage_with_sign_and_state_isolation() {
    let (mut base, attacker, model, _) = aoww_core::testkit::combat_fixture::setup().expect("native equipment fixture mandatory");
    let defender = base.st.tag_lookup["POL"];
    let p = (0..base.controller.len())
        .find(|&p| {
            base.controller[p] == defender
                && base.st.is_land(p)
                && base.st.map.neighbors(p).iter().any(|&q| base.controller[q as usize] == attacker && base.st.is_land(q as usize))
        })
        .expect("real native GER/POL border");
    stage_battle(&mut base, p, attacker, defender, 2, 0);
    base.equipment.named_inventory.divisions.retain(|id, _| base.divisions.iter().any(|d| d.id == *id));
    let ids = base.divisions.iter().filter(|d| d.owner == attacker).map(|d| d.id).collect::<Vec<_>>();
    for id in ids {
        aoww_core::testkit::combat_fixture::issue(&mut base, CountryId(attacker), model, id, 4);
        assert!(aoww_core::sim::test_runtime::named_division_combat(&base).contains_key(&id));
    }
    base.pools.cas.fill(0);
    base.buildings.land_forts[p] = 2;
    base.buildings.coastal_forts[p] = 2;
    base.state_grid.weather.fill(WeatherCondition::Clear);
    for (key, sea) in [("land_bunker_effectiveness_factor", false), ("coastal_bunker_effectiveness_factor", true)] {
        let mut case = base.clone();
        let target = if sea {
            (0..case.controller.len())
                .find(|&p| {
                    case.controller[p] == defender
                        && case.st.map.defs[p].coastal
                        && case.st.map.neighbors(p).iter().any(|&q| case.st.map.defs[q as usize].kind == crate::map::ProvKind::Sea)
                })
                .expect("real native POL coast")
        } else {
            p
        };
        if sea {
            let water =
                *case.st.map.neighbors(target).iter().find(|&&q| case.st.map.defs[q as usize].kind == crate::map::ProvKind::Sea).unwrap();
            for unit in &mut case.divisions {
                unit.loc = if unit.owner == defender { target as u32 } else { water };
                unit.next = NO_HOP;
            }
            case.buildings.land_forts[target] = 0;
            case.buildings.coastal_forts[target] = 2;
        }
        let state = crate::sim::world_map_state::state_of_province(&case, target as u32).unwrap();
        let foreign =
            (0..case.st.states.len()).find(|&s| s != state && crate::sim::world_map_state::state_holder(&case, s) == defender).unwrap();
        let zero = direct_combat_damage(&case, target, sea);
        assert!(zero > 0, "native issued battle must deal actual positive STR damage");
        let mut stronger = case.clone();
        direct_combat_effect(&mut stronger, state, &format!("{key}=1"));
        let mut weaker = case.clone();
        direct_combat_effect(&mut weaker, state, &format!("{key}=-1"));
        let mut outside = case.clone();
        direct_combat_effect(&mut outside, foreign, &format!("{key}=1"));
        assert!(direct_combat_damage(&stronger, target, sea) < zero);
        assert!(direct_combat_damage(&weaker, target, sea) > zero);
        assert_eq!(direct_combat_damage(&outside, target, sea), zero, "another state's factor cannot reach this actual battle");
        assert_eq!(stronger.buildings.land_forts[target], case.buildings.land_forts[target]);
        assert_eq!(stronger.buildings.coastal_forts[target], case.buildings.coastal_forts[target], "physical fort stocks unchanged");
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "actual native named and anonymous capture fixture required")]
fn direct_state_battle_and_fallen_capture_preserve_actual_lots_origin_and_capacity() {
    let (mut base, owner, model, _) = aoww_core::testkit::combat_fixture::setup().expect("native equipment mandatory");
    let captor = base.st.tag_lookup["POL"];
    let province = (0..base.controller.len())
        .find(|&p| {
            base.controller[p] == owner
                && base.st.is_land(p)
                && base.st.map.neighbors(p).iter().any(|&q| base.controller[q as usize] == captor && base.st.is_land(q as usize))
        })
        .expect("actual GER/POL border") as u32;
    let state = crate::sim::world_map_state::state_of_province(&base, province).unwrap();
    stage_battle(&mut base, province as usize, captor, owner, 0, 2);
    base.equipment.named_inventory.divisions.clear();
    let id = base.divisions[0].id;
    let required = base.training_state.templates[owner as usize][2].equipment_costs_from(&base.st.unit_data)[3];
    assert!(required > 0);
    let mut lots = equipment_inventory::EquipmentLots::default();
    let issued = (required * 51 / i64::from(FULL)).max(1);
    lots.0.insert(model, issued);
    lots.1.insert((model, owner), issued);
    // Explicit issued-inventory fixture; casualties below are produced by the
    // real native-profile battle and actual movement damage application.
    crate::sim::equipment_inventory::assign_named_equipment(&mut base, id, 51, lots);
    base.divisions[0].strength = 51;
    let mut anonymous = aoww_core::testkit::equipment::new_division(&mut base, CountryId(owner), province, DivisionKind::Infantry, 0);
    anonymous.strength = 51;
    let anonymous_id = anonymous.id;
    base.divisions.push(anonymous);
    base.pools.cas.fill(0);
    base.buildings.land_forts.fill(0);
    base.state_grid.weather.fill(WeatherCondition::Clear);
    let mut lost = vec![0; base.divisions.len()];
    let mut fought = vec![u32::MAX; base.divisions.len()];
    for _ in 0..24 {
        let damage = direct_combat_losses(&base, province as usize, false);
        for i in 0..base.divisions.len() {
            let before = base.divisions[i];
            let actual = damage[i].max(0).min(before.strength.max(0));
            if actual > 0 {
                lost[i] += actual;
                fought[i] = province;
                let after = direct_move_with_damage(&base, &before, false, (0, actual));
                base.divisions[i] = after;
            }
        }
        if [id, anonymous_id].iter().all(|id| base.divisions.iter().find(|d| d.id == *id).unwrap().strength <= 50) {
            break;
        }
    }
    assert!(
        [id, anonymous_id].iter().all(|id| base.divisions.iter().enumerate().any(|(i, d)| d.id == *id && d.strength <= 50 && lost[i] > 0)),
        "real combat damage must break both physical victims"
    );
    // The battle's winning holder is changed through the actual formal STATE
    // effect, then both the day's losses and the fallen remainder settle once.
    let transfer =
        crate::pdx::Script::from_block(&crate::pdx::parse(&format!("transfer_state={}", base.st.states[state].id)).0, &Default::default());
    crate::script::effect_dispatch::run_effects(&mut base, &transfer, captor);
    let mut zero = base.clone();
    let mut changed = base.clone();
    direct_combat_effect(&mut changed, state, "equipment_capture_for_controller=.5");
    let before = changed.equipment.named_inventory.captured[captor as usize].count(model);
    let old_aggregate = changed.equipment.captured[captor as usize];
    for world in [&mut zero, &mut changed] {
        settle_battle_capture(world, &lost, &fought);
        crate::sim::equipment_inventory::reconcile_named_divisions(world);
        let st = world.st.clone();
        capture_from_fallen(world, &st);
    }
    let named = changed.equipment.named_inventory.captured[captor as usize].count(model) - before;
    assert!(named > zero.equipment.named_inventory.captured[captor as usize].count(model) - before);
    assert!(named <= issued);
    let origin = changed.equipment.named_inventory.captured[captor as usize].1.get(&(model, owner)).copied().unwrap_or(0);
    assert_eq!(
        origin,
        changed.equipment.named_inventory.captured[captor as usize].count(model),
        "known source origin stays attached to every captured named piece"
    );
    assert!(changed.equipment.captured[captor as usize][0] > old_aggregate[0], "actual anonymous infantry equipment is captured too");
    assert!(changed.equipment.captured[captor as usize][3] >= named);
    assert!(changed.divisions.iter().all(|d| d.id != id && d.id != anonymous_id));
    assert!(crate::sim::equipment_inventory::named_inventory_valid(&changed));
}
fn direct_move_once(w: &World, unit: &Division, rail: bool) -> Division {
    direct_move_with_damage(w, unit, rail, (0, 0))
}
fn direct_move_with_damage(w: &World, unit: &Division, rail: bool, dmg: (i32, i32)) -> Division {
    let n = w.controller.len();
    let supplied = vec![1000; n];
    let supply = vec![1000; n];
    let incoming = vec![0; n];
    let fields = vec![0; n];
    let rails = vec![if rail { RAIL_LAND } else { RAIL_NONE }; n];
    let weather = vec![WeatherCondition::Clear; n];
    let penalties = controller_occupation_penalties(w);
    let v = combat::MoveInputs {
        st: &w.st,
        infra: &w.buildings.infra_eff,
        controller: &w.controller,
        supply: &supply,
        incoming: &incoming,
        supply_ratio: &supplied,
        field: &fields,
        orders: &w.combat.order_fields,
        rail: &rails,
        wars: &w.wars,
        weather: &weather,
        templates: &w.training_state.templates,
        passage: &[],
        province_speed: &[],
        paradrops: &[],
        zone_air_superiority: &[],
        penalties: &penalties,
    };
    let mut actual = *unit;
    combat::move_division(
        &v,
        &mut actual,
        combat::MoveUnit { dmg, hour: 0, fuel_ratio: 1000, belligerent: unit.owner.raw(), ..Default::default() },
    );
    actual
}
#[test]
fn direct_state_actual_movement_and_rail_admission_and_large_finite_speed() {
    let (mut base, _) = crate::testkit::world(WarMode::None);
    let state = (0..base.st.states.len()).find(|&s| crate::sim::world_map_state::state_holder(&base, s) == 0).unwrap();
    let a = base.st.states[state].provinces[1];
    let b = *base
        .st
        .map
        .neighbors(a as usize)
        .iter()
        .find(|&&p| p != base.st.states[state].capital && base.st.states[state].provinces.contains(&p))
        .unwrap();
    let unit = Division {
        id: 7000,
        owner: aoww_types::CountryId(0),
        loc: a,
        next: b,
        manual: true,
        order: NO_HOP,
        order_slot: NO_SLOT,
        front: aoww_types::CountryId(NONE),
        army: NONE,
        org: FULL,
        strength: FULL,
        progress_m: 100,
        ..Default::default()
    };
    let zero = direct_move_once(&base, &unit, false);
    assert!(zero.progress_m > 100);
    let mut slow = base.clone();
    direct_combat_effect(&mut slow, state, "army_speed_factor_for_controller=-.5");
    let slowed = direct_move_once(&slow, &unit, false);
    assert!(slowed.progress_m > 100 && slowed.progress_m < zero.progress_m);
    let rail = direct_move_once(&base, &unit, true);
    let mut no_rail = base.clone();
    direct_combat_effect(&mut no_rail, state, "disable_strategic_redeployment_for_controller=yes");
    let denied = direct_move_once(&no_rail, &unit, true);
    assert!(
        rail.progress_m > denied.progress_m || rail.loc == b && denied.loc != b,
        "actual movement must admit rail only in the zero restriction control"
    );
    let mut huge = base.clone();
    direct_combat_effect(&mut huge, state, "army_speed_factor_for_controller=1000000");
    let fast = direct_move_once(&huge, &unit, false);
    assert_eq!(fast.loc, b, "finite admitted coefficient must not overflow progress addition");
    assert!(fast.progress_m >= 0);
    let cap = base.st.states[state].capital;
    base.controller[cap as usize] = aoww_types::CountryId(1);
    declare_war(&mut base, CountryId(0), CountryId(1));
    let enemy_zero = direct_move_once(&base, &unit, false);
    direct_combat_effect(&mut base, state, "enemy_army_speed_factor=-.5");
    let enemy = direct_move_once(&base, &unit, false);
    assert!(enemy.progress_m < enemy_zero.progress_m && enemy.progress_m > 100);
}
