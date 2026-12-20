//! Captivity identity, original scripts and explicit rescue targets. Execution is deferred.
use aoww_core::save::Bin;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_SLOT;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::raids::RaidUnit;
use aoww_core::testkit::contracts::army_leader_visible;
use aoww_core::testkit::contracts::reconcile_captured_army_leaders;
use aoww_core::testkit::contracts::release_captured_army_leader;
use aoww_core::testkit::contracts::settle_army_hq_defeat;
use aoww_core::testkit::scenarios::capture_army_leader;
use aoww_core::testkit::scenarios::deploy_army_hq;
use aoww_core::testkit::scenarios::plan_orders;
use aoww_core::testkit::scenarios::refresh_template_combat;
use aoww_core::testkit::steps::clear_dynamic_country_state;

use std::sync::Arc;

use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;
fn fixture() -> World {
    aoww_core::testkit::leaders_world()
}
fn prison(w: &World) -> u32 {
    w.capital[1].raw()
}
fn full_round_trip(w: &World) -> World {
    let mut header = aoww_core::testkit::steps::save_header(w);
    let mut writer = Bin::writer();
    writer.header(&mut header);
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut writer);
    let saved_bytes = writer.written().unwrap();
    assert_eq!(u32::from_le_bytes(saved_bytes[5..9].try_into().unwrap()), aoww_core::save::version());
    let mut reader = Bin::reader(saved_bytes);
    let mut loaded_header = aoww_core::save::Header::default();
    reader.header(&mut loaded_header);
    assert!(!reader.is_err(), "the current complete header is accepted");
    assert_eq!(
        [loaded_header.provinces, loaded_header.states, loaded_header.countries, loaded_header.techs, loaded_header.events],
        [header.provinces, header.states, header.countries, header.techs, header.events]
    );
    let mut restored = w.clone();
    aoww_core::testkit::steps::state_all(&mut restored, &mut reader);
    reader.done().unwrap();
    restored
}

#[test]
fn capture_detaches_real_generals_and_marshals_and_rejects_reassignment() {
    let mut w = fixture();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(0), name: "Before capture".into() }),
    );
    let army = w.army_command.armies.last().unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(0), army_id: army, general: Some(0) }),
    );
    assert_eq!(w.army_command.armies.last().unwrap().general, Some(0));
    let province = prison(&w);
    let capture = capture_army_leader(&mut w, 0, 1, Some(province)).unwrap();
    assert_eq!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap().id, capture);
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, 0), 0);
    assert!(w.people.character_data.characters[0].leader.is_some());
    assert!(w.army_command.armies.iter().all(|a| a.general != Some(0)));
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(0), army_id: army, general: Some(0) }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert!(!aoww_core::sim::captured_army_leaders::army_leader_available(&w, CountryId(0), 0));
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(0), name: "Marshals".into() }),
    );
    let group = w.army_command.army_groups.last().unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(0), group_id: group, marshal: Some(2) }),
    );
    assert_eq!(w.army_command.army_groups.last().unwrap().marshal, Some(2));
    capture_army_leader(&mut w, 2, 1, Some(province)).unwrap();
    aoww_core::assert_world_unchanged!(w, {
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Army(aoww_core::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(0), group_id: group, marshal: Some(2) }),
        );
    });
    assert!(release_captured_army_leader(&mut w, 0));
    assert!(aoww_core::sim::captured_army_leaders::army_leader_available(&w, CountryId(0), 0));
    assert!(w.army_command.armies.iter().all(|a| a.general != Some(0)));
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(0), army_id: army, general: Some(0) }),
    );
    assert_eq!(w.army_command.armies.last().unwrap().general, Some(0));
}

#[test]
fn invalid_capture_parameters_and_repeat_capture_never_mutate_state() {
    let mut w = fixture();
    let province = prison(&w);
    for (character, captor, target) in
        [(u32::MAX, 1, Some(province)), (0, 0, None), (0, u16::MAX, None), (0, 1, Some(u32::MAX)), (0, 1, Some(w.capital[0].raw()))]
    {
        aoww_core::assert_world_unchanged!(w, {
            assert!(capture_army_leader(&mut w, character, captor, target).is_err());
        });
    }
    capture_army_leader(&mut w, 0, 1, Some(province)).unwrap();
    aoww_core::testkit::assert_world_unchanged!(w, assert!(capture_army_leader(&mut w, 0, 1, Some(province)).is_err()));
}

#[test]
fn native_capture_release_and_country_triggers_keep_province_and_owner_identity() {
    let mut w = fixture();
    let province = prison(&w);
    let captor = w.st.tags[1].clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("test_border_general_0 = {{ capture_by = {{ country = {captor} province = {province} }} }}")),
        0,
    );
    let c = aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap();
    assert_eq!((c.owner, c.captor, c.province), (0, 1, province));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("test_border_general_0 = { tag = ROOT }"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("test_border_general_0 = { tag = ROOT }"), 1), Some(false));
    let ctx = aoww_core::sim::raids::setup::captured_leader_raid_context(&w, 0, 0, c.id, w.capital[0].raw(), RaidUnit::default()).unwrap();
    assert_eq!(
        aoww_core::script::raids::raid_trigger(
            &w,
            &script("is_leader_visible = var:target_leader var:target_leader = { tag = ROOT }"),
            ctx
        ),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_any_captured_general = yes"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("has_any_general_captured_by = {captor}")), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("test_border_general_0 = { is_general_captured = yes }"), 0), Some(true));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("test_border_general_0 = { release_from_captivity = yes }"), 0);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_any_captured_general = no"), 0), Some(true));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("test_border_general_0 = {{ capture_by = {captor} }} test_border_general_1 = {{ capture_by = {captor} }}")),
        0,
    );
    let owner = w.st.tags[0].clone();
    let held = aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap().province;
    let s = script(&format!("{captor} = {{ release_captured_generals_from = {{ target = {owner} province = {} }} }}", w.capital[0]));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &s, 0);
    assert_eq!(w.people.captured_army_leaders.len(), 2);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{captor} = {{ release_captured_generals_from = {{ target = {owner} province = {held} }} }}")),
        0,
    );
    assert!(w.people.captured_army_leaders.is_empty());
}

#[test]
fn visibility_and_role_retirement_and_nationality_transfer_do_not_resurrect_captives() {
    let mut w = fixture();
    let province = prison(&w);
    capture_army_leader(&mut w, 0, 1, Some(province)).unwrap();
    Arc::make_mut(&mut w.people.character_data).characters[0].leader.as_mut().unwrap().visible = Some(script("always = no"));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_leader_visible = test_border_general_0"), 0), Some(false));
    Arc::make_mut(&mut w.people.character_data).characters[0].leader.as_mut().unwrap().visible =
        Some(script("unknown_captive_visibility = yes"));
    assert_eq!(army_leader_visible(&w, CountryId(0), 0), None);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("test_border_general_0 = { remove_unit_leader_role = yes }"), 0);
    assert!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).is_none());
    assert!(w.people.character_data.characters[0].leader.is_none());
    let capture = capture_army_leader(&mut w, 1, 1, Some(province)).unwrap();
    let target = w.st.tags[1].clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("test_border_general_1 = {{ set_nationality = {target} }}")),
        0,
    );
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, 1), 1);
    assert!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 1).is_none());
    assert!(capture < w.people.next_army_capture_id);
    capture_army_leader(&mut w, 2, 1, Some(province)).unwrap();
    aoww_core::testkit::scenarios::retire_character_fully(&mut w, 0, "test_border_general_2");
    assert!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 2).is_none());
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, 2), NONE);
}

#[test]
fn prison_selection_relocation_and_dead_captor_cleanup_preserve_the_known_identity() {
    let mut w = fixture();
    let provinces: Vec<_> = (0..w.controller.len()).filter(|&p| w.controller[p] == 1 && w.st.is_land(p)).collect();
    for &p in &provinces {
        Arc::make_mut(&mut w.st).vp[p] = 0;
    }
    Arc::make_mut(&mut w.st).vp[provinces[1]] = 5;
    Arc::make_mut(&mut w.st).vp[provinces[2]] = 8;
    let id = capture_army_leader(&mut w, 0, 1, None).unwrap();
    assert_eq!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap().province, provinces[2] as u32);
    w.controller[provinces[2]] = aoww_types::CountryId(0);
    reconcile_captured_army_leaders(&mut w);
    assert_eq!(
        (
            aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap().id,
            aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap().province
        ),
        (id, provinces[1] as u32)
    );
    w.alive[1] = false;
    reconcile_captured_army_leaders(&mut w);
    assert!(w.people.captured_army_leaders.is_empty());
    assert!(aoww_core::sim::captured_army_leaders::army_leader_available(&w, CountryId(0), 0));
    assert!(w.army_command.armies.iter().all(|a| a.general != Some(0)));
}

pub(super) fn rescue_world() -> (World, RaidUnit, u32, u32, u64, u64) {
    aoww_core::testkit::captured_army_leader_test_world()
}

#[test]
fn rescue_selects_a_specific_capture_in_a_shared_prison_and_returns_only_that_general() {
    let (mut w, unit, source, province, a, b) = rescue_world();
    assert!(aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, province, source, unit, 0).is_err());
    let id = aoww_core::sim::raids::setup::create_captured_leader_raid(&mut w, 0, 0, 1, b, source, unit, 0).unwrap();
    assert_eq!((w.war.conflicts.active_raids[0].target_leader, w.war.conflicts.active_raids[0].target_capture), (Some(1), Some(b)));
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    let due = w.war.conflicts.active_raids[0].remaining_hours as u64;
    w.day = due.div_ceil(24) as u32;
    w.event_queue.script_military_hour = Some(due);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, due);
    assert_eq!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap().id, a);
    assert!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 1).is_none());
    assert!(aoww_core::sim::captured_army_leaders::army_leader_available(&w, CountryId(0), 1));
    assert_eq!(
        (
            w.war.conflicts.raid_history[0].target_leader,
            w.war.conflicts.raid_history[0].target_capture,
            w.war.conflicts.raid_history[0].outcome
        ),
        (Some(1), Some(b), 2)
    );
    assert!(w.war.conflicts.active_raids[0].returning);
    assert!(!w.divisions.iter().any(|d| d.id == unit.id));
    aoww_core::testkit::raid::complete_return(&mut w, id);
    assert!(w.divisions.iter().any(|d| d.id == unit.id));
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, due);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn recapture_epoch_visibility_and_changed_prison_refuse_stale_rescue_atomically() {
    let (mut w, unit, source, province, a, _) = rescue_world();
    let id = aoww_core::sim::raids::setup::create_captured_leader_raid(&mut w, 0, 0, 0, a, source, unit, 0).unwrap();
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    release_captured_army_leader(&mut w, 0);
    let new_id = capture_army_leader(&mut w, 0, 1, Some(province)).unwrap();
    assert_ne!(a, new_id);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap_err().contains("target changed"));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

#[test]
fn controller_effect_relocates_known_prison_and_invalidates_its_old_raid_before_save() {
    let (mut w, unit, source, target, a, _) = rescue_world();
    let id = aoww_core::sim::raids::setup::create_captured_leader_raid(&mut w, 0, 0, 0, a, source, unit, 0).unwrap();
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    aoww_core::testkit::scenarios::tick_raids(&mut w);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let state_id = w.st.states[state].id;
    let owner = w.st.tags[0].clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{state_id} = {{ set_state_controller = {owner} }}")), 0);
    let c = aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap();
    assert_eq!((c.id, c.owner, c.captor), (a, 0, 1));
    assert_ne!(c.province, target);
    assert_eq!(w.controller[c.province as usize], 1);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap_err().contains("target changed"));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let restored = full_round_trip(&w);
    assert_eq!(aoww_core::testkit::world_bytes(&restored), before);
}

#[test]
fn live_epoch_cannot_be_forged_for_another_general_and_dynamic_cleanup_preserves_unique_ids() {
    let (mut w, unit, source, _, a, b) = rescue_world();
    aoww_core::sim::raids::setup::create_captured_leader_raid(&mut w, 0, 0, 0, a, source, unit, 0).unwrap();
    w.war.conflicts.active_raids[0].target_capture = Some(b);
    let mut bin = Bin::writer();
    aoww_core::testkit::scenarios::state_raids(&mut w, &mut bin);
    assert!(bin.written().is_err());
    w.war.conflicts.active_raids[0].target_capture = Some(a);
    let next = w.people.next_army_capture_id;
    // This is the same primitive used before an actual Dxx country is recycled.
    clear_dynamic_country_state(&mut w, 1);
    assert!(w.people.captured_army_leaders.is_empty());
    assert!(w.war.conflicts.active_raids.is_empty());
    assert_eq!(w.people.next_army_capture_id, next);
    assert!(aoww_core::sim::captured_army_leaders::army_leader_available(&w, CountryId(0), 0));
    assert!(aoww_core::sim::captured_army_leaders::army_leader_available(&w, CountryId(0), 1));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original captured-general rescue data")]
fn original_rescue_rule_and_preferred_prison_define_are_loaded() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    assert_eq!(w.st.defines.prison_preferred_vp, 5);
    let def = &w.st.raids.types[w.st.raids.type_index["rescue_captured_general"] as usize];
    assert_eq!(def.days_to_prepare, 60);
    assert_eq!(def.max_distance, Some(20.0));
    assert!(def.targets.iter().any(|t| matches!(t, aoww_core::raids::RaidTarget::CapturedLeader)));
    for outcome in &def.outcomes[1..] {
        assert!(outcome.victim_effects.as_ref().is_some_and(|s| s.items.iter().any(|i| i.key.as_deref() == Some("var:target_leader"))));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires the shipped HQ defeat on_action")]
fn actual_hourly_hq_death_executes_native_capture_and_wounded_branches() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let hooks = aoww_core::on_actions::load(&dir);
    assert!(hooks.get("on_deployed_leader_defeated").is_some());
    for country_leader in [false, true] {
        let (mut w, scope, tid, ordinary) = aoww_core::testkit::hq::fixture();
        let hq_unit = Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.get_mut("hq_infantry").unwrap();
        hq_unit.max_strength = 25.0;
        hq_unit.max_organisation = 60.0;
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.insert(
            "infantry".into(),
            aoww_core::units_data::SubUnit {
                name: "infantry".into(),
                group: "infantry".into(),
                max_strength: 25.0,
                max_organisation: 60.0,
                manpower: 1000,
                need: [("infantry_equipment".into(), 100)].into(),
                ..Default::default()
            },
        );
        w.training_state.templates[1][0] = DivisionTemplate { infantry_battalions: 1, ..Default::default() };
        Arc::make_mut(&mut w.st).on_actions = Arc::new(hooks.clone());
        let at = w.capital[0];
        let enemy_at = *w.st.map.neighbors(at.index()).iter().find(|&&p| w.st.is_land(p as usize)).unwrap();
        let hq = deploy_army_hq(&mut w, CountryId(0), scope, tid, at.raw()).unwrap();
        let commander = w.army_command.army_hq_deployments[0].commander;
        Arc::make_mut(&mut w.people.character_data).characters[commander as usize].country_leader = country_leader;
        w.divisions.retain(|d| d.id != ordinary);
        w.day = 3;
        w.event_queue.script_military_hour = None;
        w.controller[at.index()] = aoww_types::CountryId(0);
        w.controller[enemy_at as usize] = aoww_types::CountryId(1);
        declare_war(&mut w, CountryId(1), CountryId(0));
        let mut enemy = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), enemy_at, DivisionKind::Infantry, 0);
        enemy.strength = FULL;
        enemy.org = FULL;
        let enemy_id = enemy.id;
        w.divisions.push(enemy);
        refresh_template_combat(&mut w);
        let attacker = w.countries.template_combat[1][0].as_mut().unwrap();
        attacker.attack = u16::MAX;
        attacker.profile.soft_attack = 1_000_000.0;
        attacker.profile.hard_attack = 1_000_000.0;
        let defender = w.countries.template_combat[0][tid as usize].as_mut().unwrap();
        defender.profile.hp = 1.0;
        defender.profile.width = 1.0;
        let division = w.divisions.iter_mut().find(|d| d.id == hq).unwrap();
        division.strength = 1;
        division.org = FULL;
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::Army(aoww_core::sim::ArmyCommand::Move { owner: CountryId(1), divisions: vec![enemy_id], target: at.raw() }),
        );
        aoww_core::testkit::steps::rebuild_front(&mut w);
        plan_orders(&mut w);
        // A hostile province is attacked through the reachable order field;
        // next_hop_passage only enters friendly or permitted territory.
        let enemy = w.divisions.iter().find(|d| d.id == enemy_id).unwrap();
        assert_eq!(enemy.order, at, "the actual move order targets the HQ battle");
        assert_ne!(enemy.order_slot, NO_SLOT, "the actual attack has a reachable order field");
        assert_eq!(w.combat.order_fields[enemy.order_slot as usize][enemy_at as usize], 1, "the HQ is the adjacent hostile target");
        aoww_core::testkit::steps::hours(&mut w);
        assert!(!w.divisions.iter().any(|d| d.id == hq && d.strength > 0), "actual combat must kill the deployed HQ");
        if country_leader {
            assert!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, commander).is_none());
            assert_eq!(aoww_core::script::conditions::trigger(&w, &script("actual_general = { has_trait = wounded }"), 0), Some(true));
        } else {
            assert_eq!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, commander).map(|r| r.captor), Some(1));
        }
    }
}

#[test]
fn the_defeated_hq_hook_schedules_a_delayed_block_form_event() {
    let (mut w, _, _, _, a, _) = rescue_world();
    assert!(release_captured_army_leader(&mut w, a as u32), "the fixture general is captive; release makes him available again");
    let events = Arc::make_mut(&mut Arc::make_mut(&mut w.st).events);
    events.events.push(aoww_core::events::EventDef {
        id: "hq.defeat.late".into(),
        news: false,
        state: false,
        leader: false,
        once_marker: String::new(),
        random_tag: None,
        trigger: None,
        mtth: None,
        triggered_only: true,
        fire_only_once: false,
        title: String::new(),
        desc: String::new(),
        picture: None,
        hidden: true,
        immediate: None,
        after: None,
        options: Vec::new(),
    });
    events.insert("hq.defeat.late".into(), 0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_deployed_leader_defeated".into(),
        aoww_core::on_actions::OnActionDef {
            effects: Vec::new(),
            events: vec![aoww_core::pdx::ScriptValue::Block(script("id = hq.defeat.late days = 2"))],
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
    let capital = w.capital[1].raw();
    settle_army_hq_defeat(&mut w, (0, a as u32, 1, capital, 168));
    assert_eq!(w.event_queue.pending_hourly_events.len(), 1);
    assert_eq!(w.event_queue.pending_hourly_events[0], (216, 0, 0, 1), "owner 0 is the country, captor 1 is FROM");
}
