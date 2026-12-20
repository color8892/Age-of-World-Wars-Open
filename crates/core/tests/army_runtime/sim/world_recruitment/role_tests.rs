use aoww_core::sim::DivisionKind;
use aoww_sim_personnel::recruitment::ROLE_GROUPS;
use aoww_sim_personnel::recruitment::recruit_by_role;

fn pick(plan: &str, has_tanks: bool, counts: [u32; ROLE_GROUPS]) -> Option<DivisionKind> {
    let (mut w, data) = crate::testkit::production_world(crate::sim::WarMode::None);
    let c = data.tag("GER").unwrap() as usize;
    let rules = aoww_data::game_rules::from_texts(&[], &[plan.to_owned()]);
    std::sync::Arc::make_mut(&mut w.st).game_rules = std::sync::Arc::new(rules);
    let st = w.st.clone();
    recruit_by_role(&w, &st, c, has_tanks, &counts, |script| {
        crate::script::conditions::trigger(&w, script, aoww_types::cast::to_u16(c)) == Some(true)
    })
    .map(|(kind, _)| kind)
}

fn plan(infantry: i32, armor: i32, cavalry: i32) -> String {
    format!(
        "S = {{ ai_strategy = {{ type = role_ratio id = infantry value = {infantry} }} \
             ai_strategy = {{ type = role_ratio id = armor value = {armor} }} \
             ai_strategy = {{ type = role_ratio id = cavalry value = {cavalry} }} }}"
    )
}

#[test]
fn deployed_wings_use_owner_role_and_strict_size() {
    use aoww_world::types::AirWing;
    use aoww_world::types::AirWingType;
    let (mut w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    w.air.wings = vec![
        AirWing { id: 9001, owner: 0, count: 100, wing_type: AirWingType::Fighter, ..Default::default() },
        AirWing { id: 9002, owner: 0, count: 20, wing_type: AirWingType::CAS, ..Default::default() },
        AirWing { id: 9003, owner: 1, count: 300, wing_type: AirWingType::Fighter, ..Default::default() },
    ];
    let check = |body: &str| {
        let text = format!("has_deployed_air_force_size = {{ {body} }}");
        let script = crate::pdx::Script::from_block(&crate::pdx::parse(&text).0, &Default::default());
        crate::script::conditions::trigger(&w, &script, 0)
    };
    assert_eq!(check("size > 99 type = fighter"), Some(true));
    assert_eq!(check("size > 100 type = fighter"), Some(false));
    assert_eq!(check("size = 120"), Some(true));
    assert_eq!(check("size < 1 type = heavy_fighter"), Some(true));
    assert_eq!(check("size < 1 type = unknown"), None);
    assert_eq!(check("size > undefined_limit"), None);
    assert_eq!(check("type = cas"), None);
}

#[test]
fn country_scorer_distinguishes_candidate_capital_from_callers_capital() {
    let (mut w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    let candidate = w.st.tags[1].clone();
    let definition = crate::testkit::script(&format!(
        "targets = {{ targets = {{ {candidate} }} score = {{ base = 0 modifier = {{
            add = 1
            THIS.capital_scope = {{ owner = {{ tag = {candidate} }} }}
            FROM.capital_scope = {{ owner = {{ tag = ROOT }} }}
        }} }} }}"
    ));
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).country_scorers).insert("capitals".into(), definition);
    let effect = crate::testkit::script("get_highest_scored_country = { scorer = capitals var = chosen_country }");
    crate::script::effect_dispatch::run_effects(&mut w, &effect, 0);
    assert_eq!(w.script_vars.country_vars[0].get("chosen_country"), Some(&1.0));
    assert_eq!(w.script_vars.country_vars[1].get("chosen_country"), None);
}

#[test]
fn campaign_conditions_keep_scope_and_missing_targets_distinct() {
    let (mut w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    w.divisions.clear();
    w.event_queue.script_from = 1;
    let check = |text: &str| {
        let script = crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
        crate::script::conditions::trigger(&w, &script, 0)
    };
    assert_eq!(check("difficulty > 1 is_tutorial = no"), Some(true));
    assert_eq!(check("difficulty > 2"), Some(false));
    assert_eq!(check("is_tutorial = yes"), Some(false));
    assert_eq!(check("is_tutorial = broken"), None);
    assert_eq!(check("THIS.capital_scope = { owner = { tag = ROOT } }"), Some(true));
    assert_eq!(check("FROM.capital_scope = { owner = { tag = ROOT } }"), Some(false));
    assert_eq!(check("FROM = { ROOT = { estimated_intel_max_armor = { tag = PREV value = 0 } } }"), Some(true));
    assert_eq!(check("estimated_intel_max_armor = { tag = ROOT value > 0 }"), Some(false));
    assert_eq!(check("estimated_intel_max_armor = { tag = nonexistent value > 0 }"), None);
}

#[test]
fn template_majority_excludes_support_and_ties() {
    let (mut w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    let check = |w: &aoww_core::sim::World, unit: &str| {
        let text = format!("has_template_majority_unit = {unit}");
        let s = crate::pdx::Script::from_block(&crate::pdx::parse(&text).0, &Default::default());
        crate::script::conditions::trigger(w, &s, 0)
    };
    w.training_state.templates[0] = vec![crate::sim::DivisionTemplate {
        infantry_battalions: 2,
        cavalry_battalions: 2,
        engineer: true,
        recon: true,
        ..Default::default()
    }];
    assert_eq!(check(&w, "infantry"), Some(false));
    w.training_state.templates[0][0].infantry_battalions = 3;
    assert_eq!(check(&w, "infantry"), Some(true));
    assert_eq!(check(&w, "missing_unit"), None);
}

#[test]
fn strategy_force_target_uses_local_manpower_and_preserves_unknown_operands() {
    let (mut w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    w.divisions.clear();
    let cost = w.training_state.templates[0][0].manpower_cost_from(&w.st.unit_data);
    w.pools.manpower[0] = cost * 13;
    w.pools.manpower[1] = 0;
    let evaluate = |w: &aoww_core::sim::World, text: &str, c| {
        let script = crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
        aoww_core::script::contract::trigger_in_country(w, &script, 0, aoww_types::CountryId(c))
    };
    let plans = aoww_data::game_rules::from_texts(
        &[],
        &[
            "large = { enable = { ai_wants_divisions > 12 } ai_strategy = { type = role_ratio id = armor value = 20 } }".into(),
            "small = { enable = { ai_wants_divisions < 13 } ai_strategy = { type = role_ratio id = infantry value = 20 } }".into(),
        ],
    );
    std::sync::Arc::make_mut(&mut w.st).game_rules = std::sync::Arc::new(plans);
    let select = |w: &aoww_core::sim::World| {
        recruit_by_role(w, &w.st, 0, true, &[0; ROLE_GROUPS], |script| crate::script::conditions::trigger(w, script, 0) == Some(true))
            .map(|(kind, _)| kind)
    };
    assert_eq!(select(&w), Some(DivisionKind::Armor));
    assert_eq!(evaluate(&w, "ai_wants_divisions > 12", 0), Some(true));
    assert_eq!(evaluate(&w, "ai_wants_divisions > 12", 1), Some(false));
    assert_eq!(evaluate(&w, "ai_wants_divisions > missing_threshold", 0), None);
    w.pools.manpower[0] -= 1;
    assert_eq!(select(&w), Some(DivisionKind::Infantry));
    assert_eq!(evaluate(&w, "NOT = { ai_wants_divisions > 12 }", 0), Some(true));
    w.countries.country_mods[0].ai_desired_divisions_factor = -0.5;
    assert_eq!(evaluate(&w, "ai_wants_divisions = 6", 0), Some(true));
    let mut hq = w.training_state.templates[0][0].clone();
    hq.is_army_hq = true;
    hq.infantry_battalions = 1;
    assert_ne!(hq.manpower_cost_from(&w.st.unit_data), cost);
    w.training_state.templates[0].insert(0, hq);
    assert_eq!(evaluate(&w, "ai_wants_divisions = 6", 0), Some(true));
}

#[test]
fn recruitment_follows_the_role_ratios_against_the_divisions_already_fielded() {
    // A tie must preserve the lower group id and ignore unknown roles.
    assert_eq!(pick(&plan(1, 1, 1), true, [0; ROLE_GROUPS]), Some(DivisionKind::Infantry));
    assert_eq!(aoww_sim_personnel::recruitment::role_group("unknown_role"), None);
    // The heaviest ratio goes first from nothing.
    assert_eq!(pick(&plan(1, 100, 0), true, [0; ROLE_GROUPS]), Some(DivisionKind::Armor));
    assert_eq!(pick(&plan(100, 1, 0), true, [0; ROLE_GROUPS]), Some(DivisionKind::Infantry));
    // Once infantry is far over its share the small armor ratio is the furthest behind.
    assert_eq!(pick(&plan(100, 1, 0), true, [100, 0, 0, 0, 0, 0]), Some(DivisionKind::Armor));
    // Armor needs the technology; negatives count as zero.
    assert_eq!(pick(&plan(1, 100, 0), false, [0; ROLE_GROUPS]), Some(DivisionKind::Infantry));
    assert_eq!(pick(&plan(1, -100, 0), true, [0, 0, 5, 0, 0, 0]), Some(DivisionKind::Infantry));
    // No usable ratio at all leaves the old cadence to decide.
    assert_eq!(pick(&plan(-1, -1, 0), true, [0; ROLE_GROUPS]), None);
    let (w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    let st = w.st.clone();
    assert_eq!(
        recruit_by_role(&w, &st, 0, true, &[0; ROLE_GROUPS], |script| crate::script::conditions::trigger(&w, script, 0) == Some(true)),
        None,
        "no role plan in the data"
    );
}

#[test]
fn priority_completion_preserves_only_unfinished_entries() {
    for pending in [false, true] {
        let (mut w, data) = crate::testkit::production_world(crate::sim::WarMode::None);
        let c = data.tag("GER").unwrap() as usize;
        let st = w.st.clone();
        let equipment = w.training_state.templates[c][0].equipment_costs_from(&st.unit_data);
        let entry = |priority, days_left| crate::sim::Training {
            priority,
            days_left,
            started: true,
            equipment,
            deploy_state: u32::MAX,
            ..Default::default()
        };
        w.training_state.training[c] = vec![entry(1, 1), entry(2, 1)];
        if pending {
            w.training_state.training[c].push(entry(0, 10));
        }
        let mut spare = vec![100_000; w.controller.len()];
        aoww_core::sim::test_planners::train_queued_divisions(&mut w, &st, &mut spare);
        let remaining = &w.training_state.training[c];
        assert_eq!(remaining.len(), usize::from(pending));
        if pending {
            assert_eq!((remaining[0].priority, remaining[0].days_left), (0, 9));
        }
    }
}

#[test]
fn deployment_cache_respects_control_ties_and_rescans_after_consumption() {
    let (w, data) = crate::testkit::production_world(crate::sim::WarMode::None);
    let c = data.tag("GER").unwrap() as usize;
    let mut spare = vec![i32::MAX; w.controller.len()];
    let eligible: Vec<_> =
        w.controller.iter().enumerate().filter_map(|(p, owner)| (owner.index() == c && w.st.land[p]).then_some(p)).collect();
    assert!(eligible.len() >= 2);
    for &p in &eligible {
        spare[p] = 5;
    }
    let mut cache = aoww_sim_personnel::recruitment::best_deploy_provinces(&w, &w.st, &spare);
    assert_eq!(cache[c], Some(Some(aoww_types::cast::to_u32(eligible[0]))));
    spare[eligible[0]] -= 1;
    cache[c] = None;
    assert_eq!(
        aoww_sim_personnel::recruitment::resolve_best_deploy_province(&w, &w.st, &spare, &mut cache, c),
        Some(aoww_types::cast::to_u32(eligible[1]))
    );
    assert_eq!(cache[c], Some(Some(aoww_types::cast::to_u32(eligible[1]))));
}

#[test]
fn mixed_completion_and_cancellation_keep_queue_order_and_only_charge_new_starts() {
    let (mut w, data) = crate::testkit::production_world(crate::sim::WarMode::None);
    let c = data.tag("GER").unwrap() as usize;
    let st = w.st.clone();
    let template = &w.training_state.templates[c][0];
    let equipment = template.equipment_costs_from(&st.unit_data);
    let cost = template.manpower_cost_from(&st.unit_data);
    assert!(cost > 0);
    let entry = |priority, days_left| crate::sim::Training { priority, days_left, equipment, deploy_state: u32::MAX, ..Default::default() };
    w.pools.manpower[c] = cost;
    w.training_state.training[c] = vec![
        entry(0, 10),
        crate::sim::Training { template_id: u8::MAX, ..entry(2, 1) },
        entry(2, 1),
        entry(2, 6),
        crate::sim::Training { started: true, ..entry(1, 1) },
        crate::sim::Training { started: true, ..entry(1, 4) },
    ];
    let before = w.divisions.len();
    let mut spare = vec![100_000; w.controller.len()];
    aoww_core::sim::test_planners::train_queued_divisions(&mut w, &st, &mut spare);
    assert_eq!(w.divisions.len(), before + 2);
    assert_eq!(w.pools.manpower[c], 0);
    let remaining = &w.training_state.training[c];
    assert_eq!(
        remaining.iter().map(|t| (t.priority, t.days_left, t.started)).collect::<Vec<_>>(),
        [(0, 10, false), (2, 6, false), (1, 3, true)]
    );
}

#[test]
fn exile_reservation_invalidates_the_host_capital() {
    use aoww_sim_personnel::deployment::{Deployment, reserve_deployment};
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    let st = w.st.clone();
    let mut spare = vec![100; w.controller.len()];
    let mut cache = vec![Some(None); st.n_countries];
    w.controller[1] = aoww_types::CountryId(0);
    cache[0] = Some(Some(1));
    let request = Deployment { owner: aoww_types::CountryId(1), template_id: u8::MAX, manpower: 0, veteran: true, capital: 1 };
    assert_eq!(reserve_deployment(&mut w, &st, request, &mut spare, &mut cache), Some(1));
    assert_eq!(spare[1], 0);
    assert_eq!(cache[0], None);
    assert_eq!(cache[1], Some(None));
}

#[test]
fn country_scorer_sees_temporary_targets_only_in_their_effect_frame() {
    let (mut w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    let definition = crate::testkit::script("targets = { target_array = picks score = { base = 1 } }");
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).country_scorers).insert("picked".into(), definition);
    let effect = crate::testkit::script(&format!(
        "add_to_temp_array = {{ array = picks value = {} }} get_highest_scored_country = {{ scorer = picked var = winner }}",
        w.st.tags[1]
    ));
    crate::script::effect_dispatch::run_effects(&mut w, &effect, 0);
    assert_eq!(w.script_vars.country_vars[0].get("winner"), Some(&1.0));
    let again = crate::testkit::script("get_highest_scored_country = { scorer = picked var = later }");
    crate::script::effect_dispatch::run_effects(&mut w, &again, 0);
    assert_ne!(w.script_vars.country_vars[0].get("later"), Some(&1.0));
}

#[test]
fn missing_template_keeps_paid_equipment_cancellable() {
    let (mut w, _) = crate::testkit::production_world(crate::sim::WarMode::None);
    let st = w.st.clone();
    let mut paid = crate::sim::Training { started: true, days_left: 1, template_id: u8::MAX, ..Default::default() };
    paid.equipment[0] = 7;
    let before = w.equipment.stockpiles[0][0];
    w.training_state.training[0] = vec![paid];
    let mut spare = vec![100_000; w.controller.len()];
    aoww_core::sim::test_planners::train_queued_divisions(&mut w, &st, &mut spare);
    assert_eq!(w.training_state.training[0].len(), 1);
    assert_eq!(w.equipment.stockpiles[0][0], before);
    aoww_core::testkit::steps::cancel_training_at(&mut w, 0, 0);
    assert!(w.training_state.training[0].is_empty());
    assert_eq!(w.equipment.stockpiles[0][0], before + 7);
}
