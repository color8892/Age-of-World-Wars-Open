//! Actor generations, actual lifecycle/command entry points and native event frames.
use aoww_core::save::Bin;
use aoww_core::save::Saveable;
use aoww_core::sim::Agency;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Operative;
use aoww_core::sim::RunningOperation;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::operative_events::OperativeActorId;
use aoww_core::sim::operative_events::OperativeHookFrame;
use aoww_core::sim::operative_events::OperativeSlotLock;
use aoww_core::sim::operative_events::add_operative_actor_trait;
use aoww_core::sim::operative_events::ensure_operative_actor;
use aoww_core::sim::operative_events::next_operative_event_deadline;
use aoww_core::sim::operative_events::operative_actor;
use aoww_core::sim::operative_events::operative_actor_position;
use aoww_core::sim::operative_events::operative_holding_agency;
use aoww_core::sim::operative_events::operative_hook_frame;
use aoww_core::sim::operative_events::operative_locked_slots;
use aoww_core::testkit::scenarios::agency_factory_use;
use aoww_core::testkit::scenarios::assign_network_at;
use aoww_core::testkit::scenarios::capture_operative_actor;
use aoww_core::testkit::scenarios::disable_operative_actor;
use aoww_core::testkit::scenarios::dispatch_operative_on_action;
use aoww_core::testkit::scenarios::kill_operative_actor;
use aoww_core::testkit::scenarios::operative_events_valid;
use aoww_core::testkit::scenarios::operative_script_trigger;
use aoww_core::testkit::scenarios::run_operative_script;
use aoww_core::testkit::scenarios::tick_operative_captivity;
use aoww_core::testkit::scenarios::tick_operative_event_deadlines;
use aoww_core::testkit::scenarios::tick_operative_missions;
use aoww_core::testkit::scenarios::turn_operative_actor;
use aoww_core::testkit::steps::remove_operative;
use std::sync::Arc;

use aoww_core::testkit::script;
fn event(id: &str, effects: &str) -> aoww_core::events::EventDef {
    aoww_core::events::EventDef {
        id: id.into(),
        news: false,
        state: false,
        leader: false,
        once_marker: String::new(),
        random_tag: None,
        trigger: None,
        mtth: None,
        triggered_only: true,
        fire_only_once: false,
        title: id.into(),
        desc: id.into(),
        picture: None,
        hidden: false,
        immediate: None,
        after: None,
        options: vec![aoww_core::events::EventOption { name: format!("{id}.a"), ai_chance: None, trigger: None, effects: script(effects) }],
    }
}
fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    for agency in &mut w.people.agency[..2] {
        *agency = Some(Agency { created: true, ..Default::default() });
    }
    let events = (1..=6)
        .map(|i| event(&format!("lar_operative_event.{i}"), if i == 5 { "add_unit_leader_trait = operative_double_agent" } else { "" }))
        .collect::<Vec<_>>();
    let ids = events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
    Arc::make_mut(&mut w.st).operative_events = Arc::new(aoww_core::events::OperativeEventData {
        index: ids.iter().enumerate().map(|(i, id)| (id.clone(), i as u32)).collect(),
        events,
        catalog_ids: ids,
    });
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    for name in ["operative_double_agent", "operative_tough", "operative_escape_artist", "operative_linguist"] {
        intel.operative_traits.insert(name.into(), Default::default());
    }
    w
}
fn hook(w: &mut World, name: &str, effects: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        name.into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![script(effects)],
            events: Vec::new(),
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
}
fn live(w: &mut World, owner: u16, slot: u8) -> OperativeActorId {
    w.people.agency[owner as usize].as_mut().unwrap().operatives.push(Operative { slot, ready: true, ..Default::default() });
    ensure_operative_actor(w, CountryId(owner), slot).unwrap()
}
fn full_round_trip(w: &mut World, label: &str) -> World {
    let directory = std::path::Path::new("target/validation/stage1-v164-c1/tmp");
    std::fs::create_dir_all(directory).unwrap();
    let path = directory.join(format!("{label}-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let mut loaded = w.clone();
    let result = aoww_core::sim::save_state::load_from(&mut loaded, &path);
    std::fs::remove_file(&path).unwrap();
    result.unwrap();
    loaded
}

#[test]
fn operative_hidden_event_selects_later_available_option() {
    let mut w = fixture();
    let actor = live(&mut w, 0, 0);
    let frame = OperativeHookFrame { actor: Some(actor), ..Default::default() };
    assert_eq!(operative_script_trigger(&w, &script("always = YES"), &frame), Some(true));
    assert_eq!(operative_script_trigger(&w, &script("always = no"), &frame), Some(false));
    assert_eq!(operative_script_trigger(&w, &script("always = typo"), &frame), None);
    let events = Arc::make_mut(&mut Arc::make_mut(&mut w.st).operative_events);
    events.events[0].hidden = true;
    events.events[0].options[0].trigger = Some(script("always = no"));
    events.events[0].options.push(aoww_core::events::EventOption {
        name: "available".into(),
        ai_chance: None,
        trigger: Some(script("always = yes")),
        effects: script("set_unit_leader_flag = later_choice"),
    });
    hook(&mut w, "on_operative_captured", "operative_leader_event = { id = lar_operative_event.1 }");
    assert!(capture_operative_actor(&mut w, actor, 1));
    tick_operative_event_deadlines(&mut w, 0);
    assert_eq!(operative_actor(&w, actor).unwrap().flags, ["later_choice"]);
    assert!(w.intel.operative_event_state.pending.is_empty());
}

#[test]
fn operative_state_rejects_unrepresentable_status_lock_and_event_deadlines() {
    let mut w = fixture();
    let actor = live(&mut w, 0, 0);
    hook(&mut w, "on_operative_captured", "operative_leader_event = { id = lar_operative_event.1 hours = 1 }");
    assert!(capture_operative_actor(&mut w, actor, 1));
    assert!(operative_events_valid(&w));
    let good = w.intel.operative_event_state.clone();
    w.intel.operative_event_state.actors[0].hiding_until_hour = Some(u64::MAX);
    assert!(!operative_events_valid(&w));
    w.intel.operative_event_state = good.clone();
    w.intel.operative_event_state.actors[0].harmed_until_hour = Some(u64::MAX);
    assert!(!operative_events_valid(&w));
    w.intel.operative_event_state = good.clone();
    w.intel.operative_event_state.slot_locks.push(OperativeSlotLock { owner: 0, slot: 1, until_hour: u64::MAX });
    assert!(!operative_events_valid(&w));
    w.intel.operative_event_state = good.clone();
    w.intel.operative_event_state.pending[0].due_hour = u64::MAX;
    assert!(!operative_events_valid(&w));
    w.intel.operative_event_state = good;
    w.intel.operative_event_state.pending[0].snapshot.hiding_until_hour = Some(u64::MAX);
    assert!(!operative_events_valid(&w));
}

#[test]
fn operative_actor_anonymous_slot_reuse_cannot_receive_a_delayed_trait() {
    let mut w = fixture();
    w.session.human_country = Some(0);
    hook(&mut w, "on_operative_captured", "operative_leader_event = { id = lar_operative_event.5 days = 1 }");
    let first = live(&mut w, 0, 0);
    assert!(capture_operative_actor(&mut w, first, 1));
    remove_operative(&mut w, CountryId(0), 0);
    let replacement = live(&mut w, 0, 0);
    assert_ne!(first, replacement);
    tick_operative_event_deadlines(&mut w, 24);
    let dispatch_id = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == 0).unwrap().choice_id;
    assert_eq!(
        w.intel.operative_event_state.player_events.iter().find(|e| e.choice_id == dispatch_id).unwrap().frame.actor.unwrap().0,
        first.0
    );
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice { owner: CountryId(0), dispatch_id, option: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice { owner: CountryId(0), dispatch_id, option: 0 })],
    );
    assert!(aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0).is_empty());
    assert!(!w.intel.operative_event_state.player_events.iter().any(|e| e.recipient == 0));
    assert!(operative_events_valid(&w));
}

#[test]
fn operative_hook_capture_ignore_death_chance_survives_save_and_does_not_suppress_hooks() {
    let mut w = fixture();
    let actor = live(&mut w, 0, 0);
    hook(&mut w, "on_operative_captured", "set_unit_leader_flag = captured_hook_ran");
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    let upgrade = intel.upgrades.len() as u16;
    intel.upgrades.push(aoww_core::intelligence::UpgradeDef {
        level_modifiers: vec![[("operative_death_on_capture_chance".into(), 1.0)].into()],
        ..Default::default()
    });
    w.people.agency[0].as_mut().unwrap().upgrades.push((upgrade, 1));
    let frame = operative_hook_frame(&mut w, CountryId(0), 0, Some(1), Some(0), "").unwrap();
    run_operative_script(&mut w, &script("capture_operative = { captured_by = ROOT ignore_death_chance = yes }"), frame);
    assert_eq!(operative_actor(&w, actor).unwrap().flags, ["captured_hook_ran"]);
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().capture_checked, Some(1));
    let mut loaded = full_round_trip(&mut w, "ignore-capture-death");
    tick_operative_captivity(&mut loaded, CountryId(0));
    assert_eq!(operative_actor_position(&loaded, actor), Some((0, 0)));
    assert_eq!(loaded.people.agency[0].as_ref().unwrap().operatives[0].captured, Some(1));
    assert!(loaded.intel.operative_event_state.deaths.is_empty());
}

#[test]
fn operative_hook_capture_death_precedes_captured_flags_and_is_not_rolled_twice() {
    let mut w = fixture();
    let actor = live(&mut w, 0, 0);
    hook(
        &mut w,
        "on_operative_captured",
        "set_unit_leader_flag = must_not_run operative_leader_event = { id = lar_operative_event.6 recipient = ROOT }",
    );
    hook(&mut w, "on_operative_death", "set_unit_leader_flag = death_hook_ran operative_leader_event = { id = lar_operative_event.3 }");
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    let upgrade = intel.upgrades.len() as u16;
    intel.upgrades.push(aoww_core::intelligence::UpgradeDef {
        level_modifiers: vec![[("operative_death_on_capture_chance".into(), 1.0)].into()],
        ..Default::default()
    });
    w.people.agency[0].as_mut().unwrap().upgrades.push((upgrade, 1));
    assert!(capture_operative_actor(&mut w, actor, 1));
    assert!(operative_actor_position(&w, actor).is_none());
    assert_eq!(operative_actor(&w, actor).unwrap().flags, ["death_hook_ran"]);
    assert_eq!(w.intel.operative_event_state.pending.len(), 1);
    assert_eq!(w.intel.operative_event_state.pending[0].event, w.st.operative_events.index["lar_operative_event.3"]);
    assert_eq!(w.intel.operative_lifecycle.deaths.len(), 1);
    let mut loaded = full_round_trip(&mut w, "capture-immediate-death");
    tick_operative_captivity(&mut loaded, CountryId(0));
    assert_eq!(loaded.intel.operative_lifecycle.deaths.len(), 1);
    // A survivor cannot be rerolled after acquiring the upgrade or reloading.
    let mut survivor = fixture();
    let actor = live(&mut survivor, 0, 0);
    assert!(capture_operative_actor(&mut survivor, actor, 1));
    Arc::make_mut(&mut Arc::make_mut(&mut survivor.st).intel_data).upgrades.push(aoww_core::intelligence::UpgradeDef {
        level_modifiers: vec![[("operative_death_on_capture_chance".into(), 1.0)].into()],
        ..Default::default()
    });
    let upgrade = (survivor.st.intel_data.upgrades.len() - 1) as u16;
    survivor.people.agency[0].as_mut().unwrap().upgrades.push((upgrade, 1));
    let mut loaded = full_round_trip(&mut survivor, "capture-survivor");
    tick_operative_captivity(&mut loaded, CountryId(0));
    assert_eq!(operative_actor_position(&loaded, actor), Some((0, 0)));
    assert!(loaded.intel.operative_event_state.deaths.is_empty());
}

#[test]
fn operative_hook_temp_weights_keep_this_and_country_bindings_separate() {
    let mut w = fixture();
    let actor = live(&mut w, 0, 0);
    let frame = operative_hook_frame(&mut w, CountryId(0), 0, Some(1), Some(0), "control_trade").unwrap();
    run_operative_script(
        &mut w,
        &script(
            "set_temp_variable = { var = capture_chance value = 40 }
        random_list = { temp_var:capture_chance = { set_unit_leader_flag = picked }
            99 = { modifier = { factor = 0 operative_leader_mission = control_trade } set_unit_leader_flag = wrong } }
        ROOT = { set_country_flag = root_seen }
        FROM = { set_country_flag = from_seen }
        set_unit_leader_flag = actor_seen",
        ),
        frame,
    );
    assert_eq!(operative_actor(&w, actor).unwrap().flags, ["actor_seen", "picked"]);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = root_seen"), 1), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = from_seen"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = root_seen"), 0), Some(false));
}

#[test]
fn operative_actor_turn_keeps_archive_and_immediate_death_frame_and_forces_extra_slot() {
    let mut w = fixture();
    w.session.human_country = Some(1);
    live(&mut w, 1, 0);
    hook(
        &mut w,
        "on_operative_death",
        "FROM = { set_country_flag = native_death } operative_leader_event = { id = lar_operative_event.3 set_from_from = ROOT }",
    );
    hook(
        &mut w,
        "on_operative_captured",
        "turn_operative = { turned_by = ROOT } add_nationality = FROM operative_leader_event = { id = lar_operative_event.5 set_from_from = FROM }",
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Alice gender = female bypass_recruitment = yes }"),
        0,
    );
    let identity = w.people.agency[0].as_ref().unwrap().operatives[0].identity.unwrap();
    let archive = w.intel.recruitment.get_delivered(0, aoww_core::operative_recruitment_runtime::OperativeId(identity)).unwrap().clone();
    let actor = ensure_operative_actor(&mut w, CountryId(0), 0).unwrap();
    assert!(capture_operative_actor(&mut w, actor, 1));
    assert_eq!(operative_actor_position(&w, actor), Some((1, 1)));
    assert_eq!(w.intel.operative_event_state.deaths[0].owner, 0);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = native_death"), 0), Some(true));
    assert_eq!(w.intel.recruitment.get_delivered(0, archive.operative_id).unwrap(), &archive);
    assert_ne!(w.people.agency[1].as_ref().unwrap().operatives[1].identity, Some(identity));
    assert!(aoww_core::sim::cmd_intelligence::can_recruit_operative(&w, CountryId(1), 2).is_err());
    tick_operative_event_deadlines(&mut w, 0);
    let dispatch_id = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == 1).unwrap().choice_id;
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice { owner: CountryId(1), dispatch_id, option: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice { owner: CountryId(1), dispatch_id, option: 0 })],
    );
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(1), 1), ["operative_double_agent"]);
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_nationalities(&w, CountryId(1), 1), [w.st.tags[0].clone()]);
    assert!(operative_locked_slots(&w, CountryId(0)).contains(&0));
    assert!(operative_events_valid(&w));
    let loaded = full_round_trip(&mut w, "turn");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

#[test]
fn operative_actor_kill_locks_existing_pool_and_hiding_harm_survive_save_and_training() {
    let mut w = fixture();
    let actor = live(&mut w, 0, 0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Waiting bypass_recruitment = no }"),
        0,
    );
    let candidate = w.intel.recruitment.pool().list_candidates(0)[0].id.0;
    w.event_queue.script_military_hour = Some(7);
    assert!(kill_operative_actor(&mut w, actor, Some(1), 2));
    assert!(aoww_core::sim::cmd_intelligence::can_recruit_candidate(&w, CountryId(0), candidate).is_err());
    let deadline = 7 + w.st.defines.operative_recruitment_days as u64 * 24;
    assert_eq!(next_operative_event_deadline(&w, 7), Some(deadline));
    let mut w = full_round_trip(&mut w, "lock");
    tick_operative_event_deadlines(&mut w, deadline - 1);
    assert!(aoww_core::sim::cmd_intelligence::can_recruit_candidate(&w, CountryId(0), candidate).is_err());
    w.event_queue.script_military_hour = Some(deadline);
    tick_operative_event_deadlines(&mut w, deadline);
    assert!(aoww_core::sim::cmd_intelligence::can_recruit_candidate(&w, CountryId(0), candidate).is_ok());
    let replacement = live(&mut w, 0, 0);
    w.event_queue.script_military_hour = Some(0);
    assert!(disable_operative_actor(&mut w, replacement, 28.0, false));
    assert!(disable_operative_actor(&mut w, replacement, 90.0, true));
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert!(!w.people.agency[0].as_ref().unwrap().operatives[0].ready);
    let mut loaded = full_round_trip(&mut w, "disable");
    tick_operative_event_deadlines(&mut loaded, 28 * 24);
    assert!(!loaded.people.agency[0].as_ref().unwrap().operatives[0].ready);
    tick_operative_event_deadlines(&mut loaded, 90 * 24);
    assert!(loaded.people.agency[0].as_ref().unwrap().operatives[0].ready);
}

#[test]
fn operative_actor_holding_agency_never_grants_creation_and_cancel_keeps_transferred_agent() {
    let mut w = fixture();
    let actor = live(&mut w, 0, 0);
    w.people.agency[1] = None;
    assert!(turn_operative_actor(&mut w, actor, 1));
    for _ in 0..35 {
        aoww_core::testkit::steps::tick_intel(&mut w);
    }
    assert!(operative_holding_agency(&w, CountryId(1)));
    assert!(!w.people.agency[1].as_ref().unwrap().created);
    assert_eq!(w.people.agency[1].as_ref().unwrap().operatives.len(), 1);
    // The synthetic world has only a small economy. Fund the actual creation
    // preflight; retaining a turned operative must not waive its factory cost.
    for state in 0..w.st.states.len() {
        if aoww_core::sim::world_map_state::state_holder(&w, state) == 1 {
            w.buildings.state_civ[state] = 0;
            w.buildings.state_mil[state] = 0;
        }
    }
    w.commerce.trade.trades[1].clear();
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, 1), 0);
    assert_eq!(
        aoww_core::sim::cmd_intelligence::can_create_agency(&w, CountryId(1)).unwrap_err().to_string(),
        "not enough free civilian factories"
    );
    let state = (0..w.st.states.len()).find(|&i| aoww_core::sim::world_map_state::state_holder(&w, i) == 1).unwrap();
    w.buildings.state_civ[state] = w.st.defines.agency_creation_factories * 4;
    assert_eq!(agency_factory_use(&w, 1), 0, "holding an actor is not a creation job");
    let free_before = aoww_core::sim::trade::free_civ_factories(&w, 1);
    assert!(free_before >= w.st.defines.agency_creation_factories as i64);
    aoww_core::sim::cmd_intelligence::can_create_agency(&w, CountryId(1)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CreateAgency { owner: CountryId(1) })],
    );
    assert!(!operative_holding_agency(&w, CountryId(1)));
    assert_eq!(w.people.agency[1].as_ref().unwrap().operatives.len(), 1);
    assert_eq!(agency_factory_use(&w, 1), w.st.defines.agency_creation_factories as i64);
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, 1), free_before - w.st.defines.agency_creation_factories as i64);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelAgencyCreation { owner: CountryId(1) }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelAgencyCreation { owner: CountryId(1) })],
    );
    assert!(operative_holding_agency(&w, CountryId(1)));
    assert_eq!(operative_actor_position(&w, actor), Some((1, 0)));
    assert_eq!(agency_factory_use(&w, 1), 0);
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, 1), free_before);
    let loaded = full_round_trip(&mut w, "holding");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

#[test]
fn operative_event_player_command_and_snapshot_preserve_actual_actor_identity() {
    let mut w = fixture();
    w.session.human_country = Some(0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Alice gender = female bypass_recruitment = yes }"),
        0,
    );
    hook(&mut w, "on_operative_captured", "operative_leader_event = { id = lar_operative_event.5 set_from_from = ROOT }");
    let actor = ensure_operative_actor(&mut w, CountryId(0), 0).unwrap();
    capture_operative_actor(&mut w, actor, 1);
    tick_operative_event_deadlines(&mut w, 0);
    let event_choice_id = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == 0).unwrap().choice_id;
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(0),
            dispatch_id: event_choice_id + 1,
            option: 0,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(0),
            dispatch_id: event_choice_id + 1,
            option: 0,
        })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(0),
            dispatch_id: event_choice_id,
            option: 0,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(0),
            dispatch_id: event_choice_id,
            option: 0,
        })],
    );
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(0), 0), ["operative_double_agent"]);
}

#[test]
fn operative_event_corrupt_full_save_load_is_atomic() {
    let mut w = fixture();
    live(&mut w, 0, 0);
    let directory = std::path::Path::new("target/validation/stage1-v164-c1/tmp");
    std::fs::create_dir_all(directory).unwrap();
    let path = directory.join(format!("atomic-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut bytes = aoww_core::save::read(&path).unwrap();
    let mut section = Bin::checksum_writer();
    let mut state = w.intel.operative_event_state.clone();
    state.state(&mut section);
    let section = section.written().unwrap();
    let offsets =
        bytes.windows(section.len()).enumerate().filter_map(|(i, part)| (part == section.as_slice()).then_some(i)).collect::<Vec<_>>();
    assert_eq!(offsets.len(), 1, "the exact operative section must occur once in the full current save");
    let offset = offsets[0];
    assert_eq!(&bytes[offset..offset + 8], &state.next_actor_id.to_le_bytes());
    bytes[offset..offset + 8].copy_from_slice(&1u64.to_le_bytes());
    aoww_core::save::write(&path, bytes).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let result = aoww_core::sim::save_state::load_from(&mut w, &path);
    std::fs::remove_file(&path).unwrap();
    assert!(result.unwrap_err().to_string().contains("operative"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual operative events/on_actions")]
fn operative_event_native_catalog_keeps_old_ids_and_skill_cost_evidence() {
    let dir = aoww_core::testkit::game_dir().expect("native C1 requires game data");
    let old = aoww_core::events::load(&dir);
    let pairs = old.index.clone();
    let operatives = aoww_core::events::load_operative_events(&dir);
    let ids = std::iter::once("lar_test.1".to_owned()).chain((1..=6).map(|i| format!("lar_operative_event.{i}"))).collect::<Vec<_>>();
    assert_eq!(operatives.catalog_ids, ids);
    assert_eq!(old.index, pairs);
    for event in &operatives.events {
        assert!(event.triggered_only);
        assert_eq!(event.options.len(), 1);
        assert_eq!(
            event.options[0].effects.items.len(),
            match event.id.as_str() {
                "lar_test.1" => 2,
                "lar_operative_event.5" => 1,
                _ => 0,
            }
        );
    }
    let probe = &operatives.events[operatives.index["lar_test.1"] as usize];
    assert_eq!(probe.options[0].effects.items[0].key.as_deref(), Some("harm_operative_leader"));
    assert_eq!(probe.options[0].effects.items[1].key.as_deref(), Some("FROM"));
    let (_, data) = aoww_core::testkit::real_world(WarMode::None).expect("native C1 requires a real world");
    assert_eq!(data.events.index, pairs);
    assert_eq!(data.intel_data.operative_skills[&1].cost, 100.0);
    assert_eq!(data.intel_data.operative_skills[&2].cost, 1000.0);
    assert_eq!(data.intel_data.operative_skills[&2].modifiers.len(), 3);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual native operative lifecycle")]
fn operative_event_native_actual_capture_captivity_operation_and_player_save_continuation() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native C1 requires a real world");
    let owner = w.st.tag_lookup["ENG"];
    let target = w.st.tag_lookup["GER"];
    w.people.agency[owner as usize] = Some(Agency { created: true, ..Default::default() });
    w.people.agency[target as usize] = Some(Agency { created: true, ..Default::default() });
    let def = w.st.intel_data.operations.iter().position(|d| d.id == "operation_infiltrate_civilian").unwrap() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[def as usize].risk_chance = 1.0;
    let mut outcomes = std::collections::BTreeSet::new();
    for _ in 0..256 {
        let actor = live(&mut w, owner, 0);
        w.people.agency[owner as usize].as_mut().unwrap().operations.push(RunningOperation {
            def,
            target,
            days_left: 0,
            operatives: vec![0],
        });
        w.intel.preparation.bills.push(aoww_core::sim::intel_preparation::OperationPreparation {
            owner,
            def,
            target,
            factor: 1.0,
            started: true,
            ..Default::default()
        });
        w.intel.preparation.bills.sort_by_key(|b| (b.owner, b.def, b.target));
        aoww_core::testkit::steps::tick_intel(&mut w);
        if operative_actor_position(&w, actor).is_none() {
            outcomes.insert("death");
        } else if operative_actor(&w, actor).unwrap().owner == target {
            outcomes.insert("turn");
        } else if w.people.agency[owner as usize].as_ref().unwrap().operatives[0].captured.is_some() {
            outcomes.insert("capture");
        } else if operative_actor(&w, actor).unwrap().harmed_until_hour.is_some() {
            outcomes.insert("harm");
        } else if operative_actor(&w, actor).unwrap().hiding_until_hour.is_some() {
            outcomes.insert("hiding");
        }
        if let Some((country, slot)) = operative_actor_position(&w, actor) {
            remove_operative(&mut w, CountryId(country), slot);
        }
        if outcomes.len() == 5 {
            break;
        }
    }
    assert_eq!(outcomes, ["capture", "death", "harm", "hiding", "turn"].into_iter().collect());
    // Consume earlier trials' delayed notifications as AI before the player trial.
    tick_operative_event_deadlines(&mut w, 24);
    // Actual native capture -> one-day notice, then player command executes the queued option.
    w.session.human_country = Some(target);
    let actor = live(&mut w, owner, 0);
    add_operative_actor_trait(&mut w, actor, "operative_tough");
    assert!(capture_operative_actor(&mut w, actor, target));
    assert!(operative_actor(&w, actor).unwrap().flags.contains(&"le_clerc1".into()));
    tick_operative_event_deadlines(&mut w, 0);
    assert!(!w.intel.operative_event_state.player_events.iter().any(|e| e.recipient == target));
    let mut w = full_round_trip(&mut w, "native-capture");
    tick_operative_event_deadlines(&mut w, 24);
    let notice = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == target).unwrap().clone();
    assert_eq!(w.st.operative_events.events[notice.event as usize].id, "lar_operative_event.6");
    assert_eq!(notice.frame.from, Some(owner));
    assert_eq!(notice.frame.from_from_country, Some(target));
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(target),
            dispatch_id: notice.choice_id,
            option: 0,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(target),
            dispatch_id: notice.choice_id,
            option: 0,
        })],
    );
    let mut a = w.clone();
    let mut b = full_round_trip(&mut w, "native-resume");
    for (world, threads) in [(&mut a, 1), (&mut b, 8)] {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..3 {
                aoww_core::sim::world_day::step_day(world);
            }
        });
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&a), aoww_core::sim::world_day::checksum(&b));
    assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native mission/completion/death on_actions")]
fn operative_event_native_actual_mission_success_rewards_and_deadline_death() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native C1 requires a real world");
    let owner = w.st.tag_lookup["ENG"];
    let target = w.st.tag_lookup["GER"];
    w.people.agency[owner as usize] = Some(Agency { created: true, ..Default::default() });
    w.people.agency[target as usize] = Some(Agency { created: true, ..Default::default() });
    let actor = live(&mut w, owner, 0);
    let anchor = (0..w.st.states.len())
        .filter(|&i| aoww_core::sim::world_map_state::state_holder(&w, i) == target)
        .filter(|&i| aoww_core::sim::intel_networks::can_assign_network_at(&w, CountryId(owner), target, i as u16, &[0]).is_ok())
        .max_by_key(|&i| w.st.states[i].provinces.iter().map(|&p| w.st.vp[p as usize]).sum::<i32>())
        .unwrap() as u16;
    assign_network_at(&mut w, CountryId(owner), target, anchor, &[0]).unwrap();
    let nodes = (0..w.st.states.len())
        .filter(|&i| aoww_core::sim::world_map_state::state_holder(&w, i) == target)
        .map(|state| aoww_core::sim::intel_networks::NetworkNode { state: state as u16, strength_micro: 100_000_000 })
        .collect();
    w.intel.network_state.networks.iter_mut().find(|n| n.owner == owner && n.target == target).unwrap().nodes = nodes;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .mission_rules
        .values
        .insert("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR".into(), 100.0);
    tick_operative_missions(&mut w);
    assert!(
        operative_actor_position(&w, actor).is_none()
            || operative_actor(&w, actor).unwrap().owner == target
            || w.people.agency[owner as usize].as_ref().unwrap().operatives[0].captured.is_some()
            || operative_actor(&w, actor).unwrap().hiding_until_hour.is_some()
    );
    if let Some((country, slot)) = operative_actor_position(&w, actor) {
        remove_operative(&mut w, CountryId(country), slot);
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "create_operative_leader = { name = Hero gender = female traits = { operative_linguist } nationalities = { FRA ENG } bypass_recruitment = yes }",
        ),
        owner,
    );
    // The operative removed above can leave its slot locked, so take the slot the script used.
    let slot = w.people.agency[owner as usize].as_ref().unwrap().operatives.last().unwrap().slot;
    let captive_slot = slot + 1;
    let rescuer = ensure_operative_actor(&mut w, CountryId(owner), slot).unwrap();
    let captive = live(&mut w, owner, captive_slot);
    add_operative_actor_trait(&mut w, captive, "operative_tough");
    let rescue = w.st.intel_data.operations.iter().position(|d| d.id == "operation_rescue_operative").unwrap() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[rescue as usize].risk_chance = 0.0;
    for _ in 0..64 {
        assert!(capture_operative_actor(&mut w, captive, target));
        w.people.agency[owner as usize].as_mut().unwrap().operations.push(RunningOperation {
            def: rescue,
            target,
            days_left: 0,
            operatives: vec![slot],
        });
        // A legacy-paid operation enters the same native execution path; no invented equipment grant.
        aoww_core::testkit::steps::tick_intel(&mut w);
        assert!(
            w.people.agency[owner as usize]
                .as_ref()
                .unwrap()
                .operatives
                .iter()
                .find(|o| o.slot == captive_slot)
                .unwrap()
                .captured
                .is_none()
        );
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = just_freed_operative_flag"), owner), Some(false));
        if aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(owner), slot).contains(&"operative_escape_artist".into())
            && aoww_core::sim::operative_lifecycle::operative_nationalities(&w, CountryId(owner), slot).contains(&"GER".into())
        {
            break;
        }
    }
    assert!(aoww_core::sim::operative_lifecycle::operative_traits(&w, CountryId(owner), slot).contains(&"operative_escape_artist".into()));
    assert!(aoww_core::sim::operative_lifecycle::operative_nationalities(&w, CountryId(owner), slot).contains(&"GER".into()));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_country_flag = achievement_listen_carefully_flag"), owner),
        Some(true)
    );
    assert_eq!(w.script_vars.country_vars[owner as usize]["fra_nat"], 0.0);
    assert_eq!(w.script_vars.country_vars[owner as usize]["eng_nat"], 0.0);
    assert!(capture_operative_actor(&mut w, captive, target));
    let operative = w.people.agency[owner as usize].as_mut().unwrap().operatives.iter_mut().find(|o| o.slot == captive_slot).unwrap();
    operative.days_left = 1;
    tick_operative_captivity(&mut w, CountryId(owner));
    assert!(operative_actor_position(&w, captive).is_none());
    assert!(operative_actor_position(&w, rescuer).is_some());
    assert_eq!(w.intel.operative_event_state.deaths.last().unwrap().cause, 0);
    assert!(operative_locked_slots(&w, CountryId(owner)).contains(&captive_slot));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original captured/turn events and on_actions")]
fn operative_event_native_turn_sibling_notifications_have_unique_choices_after_save() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native C1 requires a real world");
    let owner = w.st.tag_lookup["ENG"];
    let target = w.st.tag_lookup["GER"];
    for country in [owner, target] {
        w.people.agency[country as usize] = Some(Agency { created: true, ..Default::default() });
    }
    let mut turned = None;
    for _ in 0..256 {
        let actor = live(&mut w, owner, 0);
        assert!(capture_operative_actor(&mut w, actor, target));
        if operative_actor(&w, actor).unwrap().owner == target {
            turned = Some(actor);
            break;
        }
        remove_operative(&mut w, CountryId(owner), 0);
        tick_operative_event_deadlines(&mut w, 24);
    }
    let actor = turned.expect("original 90/10 captured hook must exercise its turn branch");
    let siblings =
        w.intel.operative_event_state.pending.iter().filter(|e| e.snapshot.id == actor && e.recipient == target).collect::<Vec<_>>();
    let turn = siblings.iter().find(|e| w.st.operative_events.events[e.event as usize].id == "lar_operative_event.5").unwrap();
    let capture = siblings.iter().find(|e| w.st.operative_events.events[e.event as usize].id == "lar_operative_event.6").unwrap();
    assert_eq!(turn.frame.dispatch_id, capture.frame.dispatch_id, "same native hook seed must remain unchanged");
    assert_ne!(turn.choice_id, capture.choice_id);
    w.session.human_country = Some(target);
    tick_operative_event_deadlines(&mut w, 0);
    let mut w = full_round_trip(&mut w, "native-turn-choice");
    let first = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == target).unwrap().clone();
    assert_eq!(w.st.operative_events.events[first.event as usize].id, "lar_operative_event.5");
    let old = Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
        owner: CountryId(target),
        dispatch_id: first.choice_id,
        option: 0,
    });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&old));
    let mut w = full_round_trip(&mut w, "native-turn-chosen");
    tick_operative_event_deadlines(&mut w, 24);
    let second = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == target).unwrap().clone();
    assert_eq!(w.st.operative_events.events[second.event as usize].id, "lar_operative_event.6");
    assert_ne!(first.choice_id, second.choice_id);
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[old]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == target).unwrap(), &second);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(target),
            dispatch_id: second.choice_id,
            option: 0,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(target),
            dispatch_id: second.choice_id,
            option: 0,
        })],
    );
    assert!(!w.intel.operative_event_state.player_events.iter().any(|e| e.recipient == target));
    assert!(operative_events_valid(&w));
    // The selected capture ordering also runs against the original pills upgrade
    // and death/captured hooks: force only its documented probability to one.
    let pills = w.st.intel_data.upgrades.iter().position(|u| u.id == "upgrade_suicide_pills").unwrap() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).upgrades[pills as usize].level_modifiers[0]
        .insert("operative_death_on_capture_chance".into(), 1.0);
    w.people.agency[owner as usize].as_mut().unwrap().upgrades.push((pills, 1));
    let victim = live(&mut w, owner, 0);
    assert!(capture_operative_actor(&mut w, victim, target));
    assert!(operative_actor_position(&w, victim).is_none());
    assert!(!operative_actor(&w, victim).unwrap().flags.contains(&"le_clerc1".into()));
    let notices = w.intel.operative_event_state.pending.iter().filter(|e| e.snapshot.id == victim).collect::<Vec<_>>();
    assert_eq!(notices.len(), 1);
    assert_eq!(w.st.operative_events.events[notices[0].event as usize].id, "lar_operative_event.3");
    let saved = full_round_trip(&mut w, "native-pills-before-capture");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&saved));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires real coup operation/on_actions and daily deadlines")]
fn operative_event_native_coup_selection_uses_state_id_and_step_day_exposes_notice() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native C1 requires a real world");
    let owner = w.st.tag_lookup["ENG"];
    let target = w.st.tag_lookup["GER"];
    for country in [owner, target] {
        w.people.agency[country as usize] = Some(Agency { created: true, ..Default::default() });
    }
    w.session.human_country = Some(owner);
    let capital = aoww_core::sim::world_map_state::state_of_province(&w, w.capital[target as usize].raw());
    let state = (0..w.st.states.len())
        .find(|&i| {
            aoww_core::sim::world_map_state::state_holder(&w, i) == target
                && w.state_owner[i] == target
                && Some(i) != capital
                && w.st.states[i].id != i as u32
        })
        .unwrap();
    // Installed native IDs are currently continuous. Give this one actual state
    // a stable unused ID beyond the catalog, preserving all real province/owner
    // inputs, to exercise the non-contiguous-ID lookup and actual execution path.
    let state_id = w.st.states.iter().map(|s| s.id).max().unwrap().checked_add(100).unwrap();
    Arc::make_mut(&mut w.st).states[state].id = state_id;
    assert!(w.st.states.windows(2).any(|pair| pair[1].id != pair[0].id + 1), "the actual-state fixture must have a non-contiguous ID");
    assert_ne!(state_id, state as u32);
    assert_eq!(aoww_core::script::state_by_id(&w, state_id), Some(state));
    let def = w.st.intel_data.operations.iter().position(|d| d.id == "operation_coup_government").unwrap() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[def as usize].risk_chance = 1.0;
    let mut observed = false;
    for _ in 0..32 {
        let actor = live(&mut w, owner, 0);
        w.people.agency[owner as usize].as_mut().unwrap().operations.push(RunningOperation {
            def,
            target,
            days_left: 0,
            operatives: vec![0],
        });
        // Fully paid frozen execution fixture, with a real selected state index.
        w.intel.preparation.bills.push(aoww_core::sim::intel_preparation::OperationPreparation {
            owner,
            def,
            target,
            factor: 1.0,
            started: true,
            coup_state: Some(state as u16),
            ..Default::default()
        });
        w.intel.preparation.bills.sort_by_key(|b| (b.owner, b.def, b.target));
        aoww_core::sim::world_day::step_day(&mut w);
        if let Some(notice) =
            w.intel.operative_event_state.player_events.iter().find(|e| e.snapshot.id == actor && e.frame.from_from_state.is_some())
        {
            assert_eq!(notice.frame.from_from_state, Some(state_id));
            assert_eq!(notice.frame.root, Some(owner));
            assert_eq!(notice.frame.from, Some(target));
            assert_eq!(notice.frame.operation, Some(def));
            assert_eq!(notice.due_hour, w.day as u64 * 24, "same step_day must expose its zero-delay notice");
            let saved = full_round_trip(&mut w, "native-coup-state-notice");
            assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&saved));
            observed = true;
            break;
        }
        if let Some((country, slot)) = operative_actor_position(&w, actor) {
            remove_operative(&mut w, CountryId(country), slot);
        }
    }
    assert!(observed, "native hiding/harm notice must be visible when the actual daily execution returns");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native completed hook and actual daily execution")]
fn operative_event_native_completed_hook_zero_delay_notification_is_visible_on_return() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native C1 requires a real world");
    let owner = w.st.tag_lookup["ENG"];
    let target = w.st.tag_lookup["GER"];
    for country in [owner, target] {
        w.people.agency[country as usize] = Some(Agency { created: true, ..Default::default() });
    }
    w.session.human_country = Some(owner);
    let actor = live(&mut w, owner, 0);
    let def = w.st.intel_data.operations.iter().position(|d| d.id == "operation_infiltrate_civilian").unwrap() as u16;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operations[def as usize].risk_chance = 0.0;
    // Current native completion grants traits/nationalities, not notifications.
    // Retain those effects and append a zero-delay notification probe to prove
    // the actual completion entry drains callbacks before step_day returns.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.get_mut("on_operation_completed").unwrap().effects.push(script(
        "every_operative = { operative_leader_event = { id = lar_operative_event.2 recipient = ROOT set_from_from = FROM } }",
    ));
    w.people.agency[owner as usize].as_mut().unwrap().operations.push(RunningOperation { def, target, days_left: 0, operatives: vec![0] });
    aoww_core::sim::world_day::step_day(&mut w);
    let envelope = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == owner).unwrap().clone();
    assert_eq!(envelope.frame.actor.unwrap().0, actor.0);
    assert_eq!(w.st.operative_events.events[envelope.event as usize].id, "lar_operative_event.2");
    assert_eq!(envelope.frame.operation, Some(def));
    assert_eq!(envelope.due_hour, w.day as u64 * 24);
    let mut loaded = full_round_trip(&mut w, "native-completed-zero-delay");
    aoww_core::testkit::assert_intelligence_matches_preview(
        &loaded,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(owner),
            dispatch_id: envelope.choice_id,
            option: 0,
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut loaded,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(owner),
            dispatch_id: envelope.choice_id,
            option: 0,
        })],
    );
    assert!(!loaded.intel.operative_event_state.player_events.iter().any(|e| e.recipient == owner));
}

#[test]
fn operative_on_action_events_keep_a_block_form_delay_instead_of_dropping_it() {
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_operation_completed".into(),
        aoww_core::on_actions::OnActionDef {
            effects: Vec::new(),
            events: vec![aoww_core::pdx::ScriptValue::Block(script("id = lar_operative_event.1 hours = 5"))],
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
    let actor = live(&mut w, 0, 0);
    dispatch_operative_on_action(
        &mut w,
        "on_operation_completed",
        OperativeHookFrame { root: Some(0), actor: Some(actor), ..Default::default() },
    );
    fn due(w: &World, event: u32) -> u64 {
        w.intel
            .operative_event_state
            .pending
            .iter()
            .find(|e| e.event == event)
            .unwrap_or_else(|| panic!("event {event} not enqueued"))
            .due_hour
    }
    assert_eq!(w.intel.operative_event_state.pending.len(), 1);
    let envelope = &w.intel.operative_event_state.pending[0];
    assert_eq!((envelope.event, envelope.recipient), (0, 0));
    assert_eq!(envelope.due_hour, w.day as u64 * 24 + 5, "hours = 5 lands on the operative queue");
    // The scalar form keeps its historical zero-delay timing.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.get_mut("on_operation_completed").unwrap().events =
        vec![aoww_core::pdx::ScriptValue::Scalar("lar_operative_event.2".into())];
    dispatch_operative_on_action(
        &mut w,
        "on_operation_completed",
        OperativeHookFrame { root: Some(0), actor: Some(actor), ..Default::default() },
    );
    assert_eq!(w.intel.operative_event_state.pending.len(), 2);
    assert_eq!(due(&w, 1), w.day as u64 * 24, "scalar ids stay zero-delay");
}
