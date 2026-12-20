//! Native medical producers with explicit midcampaign prerequisites and resources.
use aoww_core::sim::World;
use aoww_core::sim::army_abilities::army_ability_scope_divisions;
use aoww_core::sim::template_of;
use aoww_core::sim::test_runtime::deployed_hq_modifier;
use aoww_core::sim::test_runtime::sickness_ability_modifier;
use aoww_core::sim::test_runtime::sickness_divisions;
use aoww_core::sim::test_runtime::sickness_exposure;
use aoww_core::sim::{ArmyAbilityScope, Command, LineKind, WarMode};
use aoww_core::sim::{CountryId, KINDS};
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;
use std::collections::BTreeSet;

fn native_raj() -> (World, u16) {
    let (w, data) = aoww_core::testkit::real_world(WarMode::None).expect("real native data required; no fallback/skip");
    let owner = data.tag("RAJ").expect("native RAJ actor");
    assert!(w.alive[owner as usize]);
    // Start from an actual native saved session. The reader owns transient phase reset.
    let w = loaded(&w, "native-session-start");
    (w, owner)
}
fn full(w: &World, _label: &str) -> Vec<u8> {
    let p = aoww_core::testkit::TempSave::new("medical");
    aoww_core::sim::save_state::save_to(w, &p).expect("strict complete Header writer");
    aoww_core::save::read(&p).unwrap()
}
fn equal(a: &World, b: &World) {
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(full(a, "equal-a"), full(b, "equal-b"));
}
fn loaded(w: &World, label: &str) -> World {
    let mut out = w.clone();
    aoww_core::testkit::load_complete(&mut out, full(w, label)).expect("actual complete Header reader");
    equal(w, &out);
    out
}
fn one_eight_day(a: &mut World, b: &mut World) {
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| {
        aoww_core::sim::world_day::step_day(a);
    });
    eight.install(|| {
        aoww_core::sim::world_day::step_day(b);
    });
    equal(a, b);
}
fn scope(w: &mut World, owner: u16) -> (ArmyAbilityScope, u32, u32) {
    // Require a positive actual native station, not a synthetic province modifier or teleported unit.
    let rules = w.st.border_war_traits.sickness.as_ref().expect("native sickness rules");
    let id = w
        .divisions
        .iter()
        .filter(|d| {
            d.owner == owner
                && d.strength > 0
                && !aoww_core::sim::naval_invasion::division_at_sea(w, d.id)
                && !division_in_airborne_transit(w, d.id)
                && w.controller.get(d.loc as usize) == Some(&aoww_types::CountryId(owner))
                && template_of(&w.training_state.templates, d).is_some_and(|t| !t.is_army_hq)
                && rules.terrain.get(&w.st.map.defs[d.loc as usize].terrain).copied().unwrap_or(0.0) > 0.0
        })
        .map(|d| d.id)
        .next()
        .expect("native RAJ needs a real stationed non-HQ division on nonzero sickness terrain");
    let commander = w.people.characters[owner as usize]
        .iter()
        .filter_map(|id| w.people.character_data.by_id.get(id).copied())
        .find(|&ch| {
            w.people.character_data.characters[ch as usize].leader.is_some()
                && !aoww_core::sim::leader_sickness::leader_sickness_info(w, ch).is_some_and(|h| h.cannot_use_abilities)
                && !w.army_command.armies.iter().any(|a| a.general == Some(ch))
                && !w.army_command.army_groups.iter().any(|g| g.marshal == Some(ch))
        })
        .expect("native available recruited army commander");
    let army = w.army_command.next_army_id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[
            Command::Army(aoww_core::sim::ArmyCommand::CreateArmyWithDivisions {
                owner: CountryId(owner),
                name: "Native medical journey".into(),
                divisions: vec![id],
            }),
            Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(owner), army_id: army, general: Some(commander) }),
        ],
    );
    let scope = ArmyAbilityScope::Army(army);
    assert_eq!(aoww_core::sim::army_abilities::army_ability_commander(w, CountryId(owner), scope), Some(commander));
    assert!(army_ability_scope_divisions(w, CountryId(owner), scope).contains(&id));
    assert_eq!(sickness_divisions(w, commander).len(), 1);
    (scope, commander, id)
}
fn mark_prerequisites(w: &mut World, owner: u16, tree: usize, index: usize, visiting: &mut BTreeSet<usize>) {
    assert!(visiting.insert(index), "native prerequisite graph must be acyclic");
    let groups = w.st.focus.trees[tree].focuses[index].prerequisites.clone();
    for group in groups {
        let selected = group
            .into_iter()
            .find(|&i| {
                let f = &w.st.focus.trees[tree].focuses[i as usize];
                f.exclusive.iter().all(|&j| !w.focus.done[owner as usize][j as usize])
            })
            .expect("legal native prerequisite alternative");
        mark_prerequisites(w, owner, tree, selected as usize, visiting);
        w.focus.done[owner as usize][selected as usize] = true;
    }
    visiting.remove(&index);
}
#[test]
fn native_raj_quinine_focus_flag_paid_ability_header_and_one_eight_continuation() {
    let (mut w, owner) = native_raj();
    let c = owner as usize;
    assert!(!w.script_vars.flags[c].contains("has_quinine"), "this journey must acquire its flag through focus completion");
    assert_eq!(w.st.focus.trees[w.focus.tree[c].expect("naturally selected native RAJ tree")].id, "indian_focus_goe");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) }),
            Command::Country(aoww_core::sim::CountryCommand::ManualFocus { owner: CountryId(owner) }),
        ],
    );
    aoww_core::sim::world_day::step_day(&mut w); // Ordinary daily initializer owns focus progress allocation.
    let (scope, commander, division) = scope(&mut w, owner);
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(owner), scope, "quinine").is_err());
    let ti = w.focus.tree[c].expect("actual active RAJ tree");
    let index =
        w.st.focus.trees[ti].focuses.iter().position(|f| f.id == "RAJ_quinine").expect("RAJ's selected native tree must expose quinine");
    assert!(!w.focus.done[c][index]);
    mark_prerequisites(&mut w, owner, ti, index, &mut BTreeSet::new());
    // Explicit legal mid-campaign fixture: actual prerequisites completed and this focus almost finished.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::CancelFocus { owner: CountryId(owner) }),
            Command::Country(aoww_core::sim::CountryCommand::ManualFocus { owner: CountryId(owner) }),
        ],
    );
    assert!(aoww_core::sim::world_technology::focus_available(&w, CountryId(owner), index as u16));
    let def = &w.st.focus.trees[ti].focuses[index];
    assert_eq!(def.available.as_ref().map_or(Some(true), |s| aoww_core::script::conditions::trigger(&w, s, owner)), Some(true));
    let days = def.days;
    assert!(days > 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::StartFocus { owner: CountryId(owner), focus: index as u16 })],
    );
    assert_eq!(w.focus.current[c], Some((index as u16, 0)));
    w.focus.current[c] = Some((index as u16, days - 1));
    assert!(!w.script_vars.flags[c].contains("has_quinine"));
    let mut continuation = loaded(&w, "focus-before-completion");
    one_eight_day(&mut w, &mut continuation);
    assert!(w.focus.done[c][index]);
    assert!(w.script_vars.flags[c].contains("has_quinine"));
    assert!(
        w.event_queue
            .events
            .iter()
            .any(|e| matches!(e,aoww_core::country_ai::Event::Focus{country,id:Some(id),..} if *country==owner&&id=="RAJ_quinine"))
    );
    assert_eq!(aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(owner), scope), Some(commander));
    let exposure = sickness_exposure(&w, commander, aoww_core::sim::army_abilities::army_ability_hour(&w)).expect("real terrain exposure");
    assert!(exposure > 0.0);
    for state in [&mut w, &mut continuation] {
        state.experience.command_power[c] = 100_000;
    }
    let plan = aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(owner), scope, "quinine")
        .expect("actual native allowed trigger known true after native focus");
    assert!(plan.cost_cp > 0);
    let cp = w.experience.command_power[c];
    let command = Command::Operations(aoww_core::sim::OperationsCommand::ActivateArmyAbility {
        owner: CountryId(owner),
        scope,
        ability: "quinine".into(),
    });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&command));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut continuation, &[command]);
    equal(&w, &continuation);
    assert_eq!(w.experience.command_power[c], cp - plan.cost_cp);
    assert!(
        sickness_ability_modifier(
            &w,
            w.divisions.iter().find(|d| d.id == division).unwrap(),
            aoww_core::sim::army_abilities::army_ability_hour(&w)
        ) < 0.0
    );
    let treated = sickness_exposure(&w, commander, aoww_core::sim::army_abilities::army_ability_hour(&w)).unwrap();
    assert!(treated < exposure);
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, commander).unwrap().exposure, Some(treated));
    let before = full(&w, "no-double-payment");
    assert!(aoww_core::sim::army_abilities::army_ability_activation_check(&w, CountryId(owner), scope, "quinine").is_err());
    assert_eq!(full(&w, "after-refusal"), before);
    let mut reopened = loaded(&w, "paid-quinine");
    one_eight_day(&mut w, &mut reopened);
}
#[test]
fn native_hq_hospital_edit_deploy_root_ready_sickness_header_and_one_eight_continuation() {
    let (mut w, owner) = native_raj();
    let c = owner as usize;
    let (scope, commander, division) = scope(&mut w, owner);
    let original_index = w.training_state.templates[c]
        .iter()
        .position(|t| {
            t.is_army_hq
                && !t.has_extra_support("hq_field_hospital")
                && (t.support_slots_used() as usize) < w.st.defines.army_hq.support_width * w.st.defines.army_hq.support_height
                && t.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none()
        })
        .expect("native RAJ fallback HQ with support room") as u8;
    let enabling =
        w.st.tech
            .techs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.enables_subunits.iter().any(|name| name == "hq_field_hospital"))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
    assert!(!enabling.is_empty());
    for i in enabling {
        w.research.researched[c][i] = true;
    }
    w.experience.army_experience[c] = 100_000;
    let mut draft = w.training_state.templates[c][original_index as usize].clone();
    draft.set_extra_support_named("hq_field_hospital", true).unwrap();
    let xp = draft.save_xp_cost(&w.training_state.templates[c], Some(original_index as usize), &w.st.defines).unwrap() * 100;
    let before_xp = w.experience.army_experience[c];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index: original_index, template: draft })],
    );
    assert_eq!(w.experience.army_experience[c], before_xp - xp);
    assert!(
        w.training_state.templates[c][original_index as usize].is_army_hq
            && w.training_state.templates[c][original_index as usize].has_extra_support("hq_field_hospital")
    );
    let at = w.divisions.iter().find(|d| d.id == division).unwrap().loc;
    let next =
        w.st.map
            .neighbors(at as usize)
            .iter()
            .copied()
            .find(|&p| w.st.land[p as usize] && w.controller[p as usize] == owner)
            .expect("actual controlled adjacent front vertices");
    let points = vec![at, next];
    assert!(aoww_core::sim::battle_plan::preview_battle_plan_path(&w, CountryId(owner), LineKind::Front, &points, None).is_ok());
    let root = w.army_command.next_plan_id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::BattlePlan(aoww_core::sim::BattlePlanCommand::CreateBattlePlan {
            owner: CountryId(owner),
            kind: LineKind::Front,
            points,
            divisions: vec![division],
            parent: None,
        })],
    );
    assert!(aoww_core::sim::army_hq::army_hq_roots(&w, CountryId(owner), scope).contains(&root));
    // Explicit available reserves, not new issued units/models or fabricated equipment IDs.
    let template = &w.training_state.templates[c][original_index as usize];
    let men = template.hq_manpower(&w.st.unit_data);
    let costs = template.equipment_costs_from(&w.st.unit_data);
    w.pools.manpower[c] += men;
    for (held, &need) in w.equipment.stockpiles[c].iter_mut().zip(&costs) {
        *held += need;
    }
    let command = Command::Operations(aoww_core::sim::OperationsCommand::DeployArmyHq {
        owner: CountryId(owner),
        scope,
        template: original_index,
        province: at,
    });
    let before_men = w.pools.manpower[c];
    let before_stock = w.equipment.stockpiles[c];
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let record =
        w.army_command.army_hq_deployments.iter().find(|r| r.owner == owner && r.scope == scope).expect("real deployed HQ receipt").clone();
    assert_eq!(w.pools.manpower[c], before_men - men);
    for k in 0..KINDS {
        assert_eq!(w.equipment.stockpiles[c][k], before_stock[k] - costs[k]);
    }
    assert!(w.divisions.iter().any(|d| d.id == record.division && d.owner == owner && d.template_id == original_index && d.strength > 0));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetArmyHqRoot { owner: CountryId(owner), scope, root })],
    );
    assert!(record.ready_hour > aoww_core::sim::army_abilities::army_ability_hour(&w));
    let initial = sickness_exposure(&w, commander, aoww_core::sim::army_abilities::army_ability_hour(&w)).unwrap();
    assert!(initial > 0.0);
    let mut continuation = loaded(&w, "deploying-hospital");
    let start = w.day;
    while w.day as u64 * 24 < record.ready_hour {
        assert!(w.day - start < 7, "bounded fixture wait exceeded seven days; do not shorten native deadline");
        one_eight_day(&mut w, &mut continuation);
    }
    assert_eq!(aoww_core::sim::army_abilities::army_ability_commander(&w, CountryId(owner), scope), Some(commander));
    let now = aoww_core::sim::army_abilities::army_ability_hour(&w);
    assert!(now >= record.ready_hour);
    let ready = sickness_exposure(&w, commander, now).unwrap();
    let d = w.divisions.iter().find(|d| d.id == division).unwrap();
    assert_eq!(d.loc, at, "exposure reduction must not come from a different terrain");
    assert_eq!(aoww_core::sim::leader_sickness::leader_sickness_info(&w, commander).unwrap().exposure, Some(ready));
    let modifier = deployed_hq_modifier(&w, d, "sickness_chance", now);
    assert!(modifier < 0.0, "native hospital reaches effective ready/root scope consumer");
    assert!(ready < initial);
    let mut unbound = w.clone();
    let command = Command::Operations(aoww_core::sim::OperationsCommand::SetArmyHqRoot { owner: CountryId(owner), scope, root: u32::MAX });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut unbound, &[command]);
    assert_eq!(deployed_hq_modifier(&unbound, unbound.divisions.iter().find(|d| d.id == division).unwrap(), "sickness_chance", now), 0.0);
    assert!(sickness_exposure(&unbound, commander, now).unwrap() > ready);
    let mut reopened = loaded(&w, "ready-hospital");
    equal(&w, &continuation);
    one_eight_day(&mut w, &mut reopened);
}
