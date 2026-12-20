//! Persistent mission effects, real consumer hooks, identity and deterministic saves.
use aoww_core::intelligence::OperationDef;
use aoww_core::intelligence::OperativeTraitDef;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::Agency;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Operative;
use aoww_core::sim::Trade;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::operative_events::ensure_operative_actor;
use aoww_core::sim::operative_events::operative_actor;
use aoww_core::sim::operative_lifecycle::OperativeProgress;
use aoww_core::sim::operative_missions::clear_operative_mission;
use aoww_core::sim::operative_missions::clear_operative_mission_country;
use aoww_core::sim::operative_missions::micro;
use aoww_core::sim::operative_missions::operative_faction_pressure_accepts;
use aoww_core::sim::operative_missions::operative_subnetwork;
use aoww_core::sim::operative_missions::state_operative_missions;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::assign_network_at;
use aoww_core::testkit::scenarios::assign_operative_mission;
use aoww_core::testkit::scenarios::operative_counter_intelligence_rating;
use aoww_core::testkit::scenarios::tick_operative_missions;
use aoww_core::testkit::scenarios::trade_opinion_milli;
use aoww_core::testkit::steps::remove_operative;
use aoww_core::testkit::steps::send_diplomatic_request;
use aoww_core::testkit::steps::set_intel_network_quiet;
use aoww_core::testkit::steps::tick_intel_networks;
use std::sync::Arc;

fn fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(36, 3, &["AAA", "BBB", "CCC"], 0, 10);
    for state in &mut data.states {
        state.victory_points[0].1 = 15;
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(36, 3, 0)), &data, WarMode::None, 1.0);
    for agency in &mut w.people.agency[..3] {
        *agency = Some(Agency {
            created: true,
            operatives: (0..4).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
            ..Default::default()
        });
    }
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .mission_rules
        .values
        .insert("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR".into(), 0.0);
    w
}
fn states(w: &World, target: u16) -> Vec<u16> {
    (0..w.st.states.len()).filter(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == target).map(|s| s as u16).collect()
}
fn post(w: &mut World, owner: u16, slot: u8, mission: u8, target: u16) {
    let state = if mission == 0 { None } else { Some(states(w, target)[0]) };
    assign_operative_mission(w, CountryId(owner), slot, mission, target, state).unwrap();
}
fn advance(w: &mut World) {
    tick_operative_missions(w);
    w.day += 1;
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.000_001, "{a} != {b}");
}
fn trait_on(w: &mut World, owner: u16, slot: u8, id: &str, modifiers: &[(&str, f32)]) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operative_traits.insert(
        id.into(),
        OperativeTraitDef { modifiers: modifiers.iter().map(|(k, v)| ((*k).into(), *v)).collect(), ..Default::default() },
    );
    let identity = w.people.agency[owner as usize].as_ref().unwrap().operatives.iter().find(|o| o.slot == slot).unwrap().identity;
    if let Some(p) = w.intel.operative_lifecycle.progress.iter_mut().find(|p| p.owner == owner && p.slot == slot) {
        p.earned_traits.push(id.into());
        p.earned_traits.sort();
    } else {
        w.intel.operative_lifecycle.progress.push(OperativeProgress {
            owner,
            slot,
            identity,
            earned_traits: vec![id.into()],
            ..Default::default()
        });
    }
    w.intel.operative_lifecycle.progress.sort_by_key(|p| (p.owner, p.slot));
}
fn network(w: &mut World, owner: u16, target: u16, value: f64) {
    let nodes = states(w, target)
        .into_iter()
        .map(|state| aoww_core::sim::intel_networks::NetworkNode { state, strength_micro: micro(value) })
        .collect();
    w.intel.network_state.networks.retain(|n| n.owner != owner || n.target != target);
    w.intel.network_state.networks.push(aoww_core::sim::intel_networks::GeographicNetwork {
        owner,
        target,
        nodes,
        last_day: Some(w.day),
        ..Default::default()
    });
    w.intel.network_state.networks.sort_by_key(|n| (n.owner, n.target));
}
fn header(w: &World) -> Header {
    aoww_core::testkit::steps::save_header(w)
}
fn section(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut header(w));
    state_operative_missions(w, &mut b);
    b.written().map_err(String::from)
}
fn restore(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_operative_missions(w, &mut b);
    b.done().map_err(String::from)
}

fn full_round_trip(w: &mut World, label: &str) -> World {
    // world_bytes intentionally omits the save header. Full-save tests must use
    // the production writer/reader so version gates and staged validation run.
    let dir = std::path::Path::new("target/validation/parallel-projects/tmp");
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("operative-missions-{label}-{}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let mut loaded = w.clone();
    let result = aoww_core::sim::save_state::load_from(&mut loaded, &path);
    std::fs::remove_file(&path).unwrap();
    result.unwrap();
    loaded
}

#[test]
fn operative_missions_command_query_preflight_is_pure_and_busy_gates_are_atomic() {
    let mut w = fixture();
    let state = states(&w, 1)[0];
    let command = Command::OperativeMission(aoww_core::sim::OperativeMissionCommand::AssignOperativeMission {
        owner: CountryId(0),
        slot: 0,
        mission: 1,
        target: 1,
        state: Some(state),
    });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert!(aoww_core::sim::operative_missions::operative_mission_busy(&w, CountryId(0), 0));
    assert!(aoww_core::sim::intel_networks::can_assign_network_at(&w, CountryId(0), 1, state, &[0]).is_err());
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.operations.push(OperationDef { id: "operation_infiltrate_civilian".into(), operatives: 1, ..Default::default() });
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[0]).is_err());
    let before = aoww_core::testkit::world_bytes(&w);
    for (slot, mission, target, state) in
        [(0, 2, 1, Some(state)), (1, 255, 1, Some(state)), (1, 1, 0, Some(state)), (1, 1, 1, None), (255, 1, 1, Some(state))]
    {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::OperativeMission(aoww_core::sim::OperativeMissionCommand::AssignOperativeMission {
                owner: CountryId(0),
                slot,
                mission,
                target,
                state,
            })],
        );
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let command =
        Command::OperativeMission(aoww_core::sim::OperativeMissionCommand::RecallOperativeMission { owner: CountryId(0), slot: 0 });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert!(!aoww_core::sim::operative_missions::operative_mission_busy(&w, CountryId(0), 0));
    assert!(aoww_core::sim::intel_networks::can_assign_network_at(&w, CountryId(0), 1, state, &[0]).is_ok());
}

#[test]
fn operative_missions_trade_native_drift_trait_stacking_cap_decay_and_daily_clock() {
    let mut w = fixture();
    trait_on(&mut w, 0, 0, "commercial", &[("control_trade_mission_factor", 0.2)]);
    post(&mut w, 0, 0, 1, 1);
    post(&mut w, 0, 1, 1, 1);
    advance(&mut w);
    close(aoww_core::sim::operative_missions::operative_trade_influence(&w, CountryId(0), 1), 0.85);
    let xp = aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().xp_milli;
    assert_eq!(xp, 137);
    w.day -= 1;
    let hash = aoww_core::sim::world_day::checksum(&w);
    tick_operative_missions(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().xp_milli, xp);
    w.day += 1;
    for _ in 0..100 {
        advance(&mut w);
    }
    close(aoww_core::sim::operative_missions::operative_trade_influence(&w, CountryId(0), 1), 50.0);
    clear_operative_mission(&mut w, CountryId(0), 0);
    clear_operative_mission(&mut w, CountryId(0), 1);
    advance(&mut w);
    close(aoww_core::sim::operative_missions::operative_trade_influence(&w, CountryId(0), 1), 49.9);
    post(&mut w, 0, 0, 1, 1);
    w.people.agency[0].as_mut().unwrap().building = Some((0, 3));
    let xp = aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().xp_milli;
    advance(&mut w);
    close(aoww_core::sim::operative_missions::operative_trade_influence(&w, CountryId(0), 1), 49.8);
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().xp_milli, xp);
}

#[test]
fn operative_missions_control_trade_changes_actual_scarce_export_allocation_and_keeps_zero_order() {
    let mut w = fixture();
    // Isolate the mission's scarce-export priority from diplomatic opinion.
    // These different-party pairs have an explicitly known zero relation.
    w.politics.ideology[2] = aoww_core::country_ai::Ideology::Democratic;
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    w.politics.ideology[1] = aoww_core::country_ai::Ideology::Fascism;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).opinion_data).insert("different_party_types".into(), Some(0));
    assert_eq!(trade_opinion_milli(&w, 2, 0), Some(0));
    assert_eq!(trade_opinion_milli(&w, 2, 1), Some(0));
    for buyer in [0, 1] {
        w.commerce.trade.trades[buyer].push(Trade { seller: 2, res: res::STEEL as u8, factories: 1, manual: true, sea: false });
    }
    let mut offers = vec![[0; res::N]; 3];
    offers[2][res::STEEL] = 8;
    let mut extra = vec![[0; res::N]; 3];
    let zero = aoww_core::sim::trade::serve_manual_contracts(&w, &mut offers, &mut extra);
    assert!(zero[0][0] > 0);
    assert_eq!(zero[1][0], 0);
    post(&mut w, 1, 0, 1, 2);
    advance(&mut w);
    offers[2][res::STEEL] = 8;
    let influenced = aoww_core::sim::trade::serve_manual_contracts(&w, &mut offers, &mut extra);
    assert_eq!(influenced[0][0], 0);
    assert_eq!(influenced[1][0], zero[0][0]);
    clear_operative_mission(&mut w, CountryId(1), 0);
    for _ in 0..6 {
        advance(&mut w);
    }
    offers[2][res::STEEL] = 8;
    assert_eq!(
        aoww_core::sim::trade::serve_manual_contracts(&w, &mut offers, &mut extra),
        zero,
        "fully decayed influence restores original stable contract order"
    );
}

#[test]
fn operative_missions_pressure_faction_stacking_cap_decay_and_true_request_directions() {
    use aoww_core::diplomacy::RequestKind;
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules.base_join_tension[0] = 0.8;
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    w.politics.ideology[2] = aoww_core::country_ai::Ideology::Democratic;
    trait_on(&mut w, 1, 0, "commercial", &[("diplomatic_pressure_mission_factor", 0.2)]);
    post(&mut w, 0, 0, 2, 2);
    post(&mut w, 1, 0, 2, 2);
    advance(&mut w);
    let (score, tension) = aoww_core::sim::operative_missions::operative_diplomatic_pressure(&w, CountryId(0), 2);
    close(score, 0.68);
    close(tension, 0.0017);
    close(aoww_core::sim::operative_missions::operative_diplomatic_pressure(&w, CountryId(1), 2).0, score);
    w.statecraft.world_tension.tension = 600;
    assert!(!aoww_core::diplomacy::can_request(&w, 0, 2, RequestKind::FactionInvite));
    assert!(!aoww_core::diplomacy::can_request(&w, 2, 0, RequestKind::FactionJoin));
    for _ in 0..125 {
        advance(&mut w);
    }
    let (score, tension) = aoww_core::sim::operative_missions::operative_diplomatic_pressure(&w, CountryId(0), 2);
    close(score, 20.0);
    close(tension, 0.20);
    assert!(aoww_core::diplomacy::can_request(&w, 0, 2, RequestKind::FactionInvite));
    assert!(aoww_core::diplomacy::can_request(&w, 2, 0, RequestKind::FactionJoin));
    assert!(operative_faction_pressure_accepts(&w, 0, 2, false));
    assert!(!operative_faction_pressure_accepts(&w, 2, 0, false), "reverse pressure is not invented");
    let mut joined = w.clone();
    send_diplomatic_request(&mut joined, 2, 0, RequestKind::FactionJoin);
    assert!(aoww_core::sim::world_autonomy::same_faction(&joined, 0, 2));
    assert!(joined.diplomacy.diplomacy_outcomes.last().unwrap().accepted);
    send_diplomatic_request(&mut w, 0, 2, RequestKind::FactionInvite);
    assert!(aoww_core::sim::world_autonomy::same_faction(&w, 0, 2));
    assert!(w.diplomacy.diplomacy_outcomes.last().unwrap().accepted);
    clear_operative_mission(&mut w, CountryId(0), 0);
    clear_operative_mission(&mut w, CountryId(1), 0);
    advance(&mut w);
    close(aoww_core::sim::operative_missions::operative_diplomatic_pressure(&w, CountryId(0), 2).0, 19.6);
    close(aoww_core::sim::operative_missions::operative_diplomatic_pressure(&w, CountryId(0), 2).1, 0.199);
}

#[test]
fn operative_missions_counter_traits_change_defense_network_ceiling_and_detection() {
    let mut w = fixture();
    let state = states(&w, 1)[0];
    assign_network_at(&mut w, CountryId(0), 1, state, &[0]).unwrap();
    trait_on(&mut w, 1, 0, "interrogator", &[("intelligence_agency_defense", 0.2)]);
    post(&mut w, 1, 0, 0, 1);
    post(&mut w, 1, 1, 0, 1);
    close(operative_counter_intelligence_rating(&w, 1), 1.7);
    close(aoww_core::sim::operative_missions::operative_agency_defense(&w, 1), 1.7);
    w.intel.network_state.networks[0].nodes = vec![aoww_core::sim::intel_networks::NetworkNode { state, strength_micro: micro(90.0) }];
    tick_intel_networks(&mut w);
    close(aoww_core::sim::intel_networks::intel_network_strength_in(&w, CountryId(0), 1, state), 87.5);
}

#[test]
fn operative_missions_boost_ideology_changes_normalized_parties_and_uses_trait_coverage_defense() {
    let mut w = fixture();
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Communism;
    w.politics.popularity[1] = [0.4, 0.1, 0.2, 0.3];
    network(&mut w, 0, 1, 50.0);
    trait_on(&mut w, 0, 0, "orator", &[("boost_ideology_mission_factor", 0.2)]);
    let anchor = states(&w, 1)[0];
    let coverage = operative_subnetwork(&w, CountryId(0), 1, anchor).2;
    assert!(coverage > 0.0);
    let drift = aoww_core::sim::operative_missions::operative_mission_daily_effect(&w, CountryId(0), 0, 3, 1, Some(anchor)).0;
    close(drift, 0.12 * coverage);
    post(&mut w, 0, 0, 3, 1);
    advance(&mut w);
    close(w.politics.popularity[1][2], 0.2 + drift / 100.0);
    close(w.politics.popularity[1].iter().sum(), 1.0);
    assert!(w.politics.popularity[1][0] < 0.4);
    assert_eq!(aoww_core::sim::operative_lifecycle::operative_progress(&w, CountryId(0), 0).unwrap().xp_milli, 274);
    let previous = w.politics.popularity[1];
    post(&mut w, 1, 0, 0, 1);
    advance(&mut w);
    assert_eq!(w.politics.popularity[1], previous, "defense subtracts native drift before stacking");
    clear_operative_mission(&mut w, CountryId(1), 0);
    w.intel.network_state.networks[0].nodes.clear();
    let previous = w.politics.popularity[1];
    advance(&mut w);
    assert_eq!(w.politics.popularity[1], previous);
}

#[test]
fn operative_missions_network_detection_applies_traits_gates_and_really_captures_once() {
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_operative_on_mission_spotted".into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![aoww_core::pdx::Script::from_block(
                &aoww_core::pdx::parse("capture_operative = { captured_by = ROOT }").0,
                &Default::default(),
            )],
            events: Vec::new(),
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
    let anchor = states(&w, 1)[0];
    assign_network_at(&mut w, CountryId(0), 1, anchor, &[0]).unwrap();
    network(&mut w, 0, 1, 50.0);
    // Replacing just the fixture's nodes retains the real assignment's identity.
    w.intel.network_state.networks[0].agents.push(aoww_core::sim::intel_networks::NetworkAgent { slot: 0, identity: None, anchor });
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .mission_rules
        .values
        .insert("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR".into(), 0.01);
    let baseline = aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None);
    assert!(baseline > 0.0);
    trait_on(&mut w, 0, 0, "commando", &[("own_operative_detection_chance_factor", -0.1)]);
    close(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), baseline * 0.9);
    for node in &mut w.intel.network_state.networks[0].nodes {
        node.strength_micro = micro(9.0);
    }
    close(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), 0.0);
    for node in &mut w.intel.network_state.networks[0].nodes {
        node.strength_micro = micro(50.0);
    }
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .mission_rules
        .values
        .insert("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR".into(), 100.0);
    close(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), 1.0);
    tick_operative_missions(&mut w);
    let live = &w.people.agency[0].as_ref().unwrap().operatives[0];
    assert_eq!(live.captured, Some(1));
    assert!(!live.ready);
    assert_eq!(live.days_left, w.st.defines.operative_capture_days);
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert!(w.intel.network_state.networks[0].agents.is_empty());
    aoww_core::testkit::assert_world_unchanged!(w, tick_operative_missions(&mut w));
}

#[test]
fn operative_missions_quiet_networks_roll_the_quiet_detection_factor_without_build_gates() {
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .mission_rules
        .values
        .insert("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR".into(), 0.01);
    let anchor = states(&w, 1)[0];
    assign_network_at(&mut w, CountryId(0), 1, anchor, &[0]).unwrap();
    network(&mut w, 0, 1, 1.0);
    w.intel.network_state.networks[0].agents.push(aoww_core::sim::intel_networks::NetworkAgent { slot: 0, identity: None, anchor });
    // A network below the build-detection gates is not detected while building.
    close(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), 0.0);
    // Going quiet skips the build gates and rolls the quiet factor (index 2):
    // the native quiet factor is nonzero, so quiet networks are not
    // categorically undetectable.
    set_intel_network_quiet(&mut w, CountryId(0), 1, true).unwrap();
    let baseline = aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None);
    assert!(baseline > 0.0);
    {
        let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules;
        rules.detection_factors[1] = 0.0;
        rules.detection_factors[2] = 2.0;
    }
    close(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), 2.0 * baseline);
    {
        let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).mission_rules;
        rules.detection_factors[1] = 1.0;
        rules.detection_factors[2] = 1.0;
    }
    close(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), baseline);
}

#[test]
fn operative_missions_network_spotted_hook_distinguishes_quiet_and_build_and_resumes_once() {
    for quiet in [false, true] {
        let mut w = fixture();
        let script = aoww_core::pdx::Script::from_block(
            &aoww_core::pdx::parse(
                "if = { limit = { operative_leader_mission = quiet_intel_network }
                    set_unit_leader_flag = quiet_seen }
                 if = { limit = { operative_leader_mission = build_intel_network }
                    set_unit_leader_flag = build_seen }",
            )
            .0,
            &Default::default(),
        );
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
            "on_operative_on_mission_spotted".into(),
            aoww_core::on_actions::OnActionDef { effects: vec![script], ..Default::default() },
        );
        let anchor = states(&w, 1)[0];
        assign_network_at(&mut w, CountryId(0), 1, anchor, &[0]).unwrap();
        network(&mut w, 0, 1, 50.0);
        w.intel.network_state.networks[0].agents.push(aoww_core::sim::intel_networks::NetworkAgent { slot: 0, identity: None, anchor });
        if quiet {
            set_intel_network_quiet(&mut w, CountryId(0), 1, true).unwrap();
        }
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
            .mission_rules
            .values
            .insert("INTEL_NETWORK_DETECTION_GLOBAL_FACTOR".into(), 100.0);
        close(aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None), 1.0);
        let actor = ensure_operative_actor(&mut w, CountryId(0), 0).unwrap();
        tick_operative_missions(&mut w);
        let flags = &operative_actor(&w, actor).unwrap().flags;
        assert_eq!(flags.iter().any(|f| f == "quiet_seen"), quiet);
        assert_eq!(flags.iter().any(|f| f == "build_seen"), !quiet);

        let after = aoww_core::testkit::world_bytes(&w);
        tick_operative_missions(&mut w);
        assert_eq!(aoww_core::testkit::world_bytes(&w), after, "same-day retry must not dispatch again");
        let mut loaded = full_round_trip(&mut w, if quiet { "quiet-spotted" } else { "build-spotted" });
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), after);
        tick_operative_missions(&mut loaded);
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), after, "reload keeps the daily dispatch clock");
        for world in [&mut w, &mut loaded] {
            world.day += 1;
            tick_operative_missions(world);
        }
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    }
}

#[test]
fn operative_missions_occupation_identity_replacement_death_and_annexation_release_posts() {
    let mut w = fixture();
    post(&mut w, 0, 0, 1, 1);
    let state = states(&w, 1)[0];
    for &p in &w.st.states[state as usize].provinces {
        w.controller[p as usize] = aoww_types::CountryId(2);
    }
    assert!(!aoww_core::sim::operative_missions::operative_mission_busy(&w, CountryId(0), 0));
    advance(&mut w);
    assert!(w.intel.operative_mission_state.missions.is_empty());
    assert_eq!(aoww_core::sim::operative_missions::operative_trade_influence(&w, CountryId(0), 1), 0.0);
    post(&mut w, 0, 0, 1, 2);
    w.people.agency[0].as_mut().unwrap().operatives[0].identity = Some(12345);
    assert!(!aoww_core::sim::operative_missions::operative_mission_busy(&w, CountryId(0), 0));
    advance(&mut w);
    assert!(w.intel.operative_mission_state.missions.is_empty());
    w.people.agency[0].as_mut().unwrap().operatives[0].identity = None;
    post(&mut w, 0, 0, 1, 2);
    advance(&mut w);
    remove_operative(&mut w, CountryId(0), 0);
    assert!(w.intel.operative_mission_state.missions.is_empty(), "retirement removes posts immediately before paused saves");
    clear_operative_mission_country(&mut w, CountryId(2));
    assert!(w.intel.operative_mission_state.influence.is_empty());
}

#[test]
fn operative_missions_save_round_trip_preserves_clock_effects_and_rejects_bad_identity_atomically() {
    let mut w = fixture();
    post(&mut w, 0, 0, 1, 1);
    advance(&mut w);
    let original = w.intel.operative_mission_state.clone();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let bytes = section(&mut w).unwrap();
    let mut loaded = w.clone();
    loaded.intel.operative_mission_state = Default::default();
    restore(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.intel.operative_mission_state, original);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    loaded.day -= 1;
    let state = loaded.intel.operative_mission_state.clone();
    tick_operative_missions(&mut loaded);
    assert_eq!(loaded.intel.operative_mission_state, state);
    let mut variants = Vec::new();
    let mut bad = original.clone();
    bad.missions[0].identity = Some(333);
    variants.push(bad);
    let mut bad = original.clone();
    bad.last_day = Some(w.day + 1);
    variants.push(bad);
    let mut bad = original.clone();
    bad.missions.push(bad.missions[0].clone());
    variants.push(bad);
    let mut bad = original.clone();
    bad.influence[0].trade_micro = micro(51.0);
    variants.push(bad);
    let mut bad = original.clone();
    bad.influence[0].target = 99;
    variants.push(bad);
    for mut bad in variants {
        let mut b = Bin::writer();
        b.header(&mut header(&w));
        b.item(&mut bad);
        assert!(restore(&mut w, b.written().unwrap()).is_err());
        assert_eq!(w.intel.operative_mission_state, original);
    }
    let full = full_round_trip(&mut w, "clock-and-effects");
    assert_eq!(full.intel.operative_mission_state, original);
    assert_eq!(aoww_core::sim::world_day::checksum(&full), checksum);
}

#[test]
fn operative_missions_named_identity_survives_save_and_same_slot_recruit_cannot_inherit_task() {
    let mut w = fixture();
    w.people.agency[0].as_mut().unwrap().operatives.clear();
    let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Archivist bypass_recruitment = yes }"),
        0,
    );
    let identity = w.people.agency[0].as_ref().unwrap().operatives[0].identity.unwrap();
    post(&mut w, 0, 0, 1, 1);
    advance(&mut w);
    let mut loaded = full_round_trip(&mut w, "named-identity");
    assert_eq!(loaded.intel.operative_mission_state.missions[0].identity, Some(identity));
    assert_eq!(
        aoww_core::sim::operative_recruitment::operative_name(
            &loaded,
            CountryId(0),
            &loaded.people.agency[0].as_ref().unwrap().operatives[0]
        ),
        Some("Archivist")
    );
    remove_operative(&mut loaded, CountryId(0), 0);
    assert!(loaded.intel.operative_mission_state.missions.is_empty());
    aoww_core::script::effect_dispatch::run_effects(
        &mut loaded,
        &script("create_operative_leader = { name = Successor bypass_recruitment = yes }"),
        0,
    );
    let successor = loaded.people.agency[0].as_ref().unwrap().operatives[0].identity.unwrap();
    assert_ne!(successor, identity);
    assert_eq!(loaded.people.agency[0].as_ref().unwrap().operatives[0].slot, 0);
    assert!(!aoww_core::sim::operative_missions::operative_mission_busy(&loaded, CountryId(0), 0));
    assert!(aoww_core::sim::operative_missions::operative_assigned_mission(&loaded, CountryId(0), 0).is_none());
    post(&mut loaded, 0, 0, 1, 1);
    assert_eq!(loaded.intel.operative_mission_state.missions[0].identity, Some(successor));
}

#[test]
fn operative_missions_assignment_order_and_thread_pool_size_leave_identical_effects_and_checksums() {
    let mut seed = fixture();
    network(&mut seed, 0, 1, 50.0);
    seed.politics.ideology[0] = aoww_core::country_ai::Ideology::Communism;
    trait_on(&mut seed, 0, 0, "orator", &[("boost_ideology_mission_factor", 0.2)]);
    trait_on(&mut seed, 1, 0, "defender", &[("intelligence_agency_defense", -0.9)]);
    let assignments = [(0, 0, 3, 1), (1, 0, 0, 1), (2, 0, 1, 1), (0, 1, 2, 2)];
    let mut outcomes = Vec::new();
    for (threads, reverse) in [(1, false), (8, true)] {
        let mut w = seed.clone();
        let mut commands = assignments.to_vec();
        if reverse {
            commands.reverse();
        }
        for (owner, slot, kind, target) in commands {
            post(&mut w, owner, slot, kind, target);
        }
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            for _ in 0..20 {
                advance(&mut w);
            }
        });
        outcomes.push((aoww_core::sim::world_day::checksum(&w), aoww_core::testkit::world_bytes(&w), w.politics.popularity[1]));
    }
    assert_eq!(outcomes[0], outcomes[1]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native operative trait data")]
fn operative_missions_native_five_trait_modifiers_have_executable_consumers() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let data = aoww_core::intelligence::load(&dir).unwrap();
    let mut w = fixture();
    Arc::make_mut(&mut w.st).intel_data = Arc::new(data);
    let keys = [
        "own_operative_detection_chance_factor",
        "intelligence_agency_defense",
        "control_trade_mission_factor",
        "diplomatic_pressure_mission_factor",
        "boost_ideology_mission_factor",
    ];
    for key in keys {
        let trait_id =
            w.st.intel_data.operative_traits.iter().find(|(_, t)| t.modifiers.contains_key(key)).map(|(id, _)| id.clone()).unwrap();
        assert!(!w.st.intel_data.operative_traits[&trait_id].unsupported.contains(&key.to_owned()), "{key}");
        let mut boosted = w.clone();
        boosted.intel.operative_lifecycle.progress.push(OperativeProgress {
            owner: 0,
            slot: 0,
            earned_traits: vec![trait_id],
            ..Default::default()
        });
        let (mission, target) = match key {
            "intelligence_agency_defense" => (0, 0),
            "control_trade_mission_factor" => (1, 1),
            "diplomatic_pressure_mission_factor" => (2, 1),
            _ => (3, 1),
        };
        if key == "own_operative_detection_chance_factor" {
            network(&mut w, 0, 1, 50.0);
            network(&mut boosted, 0, 1, 50.0);
            let anchor = states(&w, 1)[0];
            assert!(
                aoww_core::sim::operative_missions::operative_mission_detection_chance(&boosted, CountryId(0), 0, 1, anchor, None)
                    < aoww_core::sim::operative_missions::operative_mission_detection_chance(&w, CountryId(0), 0, 1, anchor, None)
            );
        } else {
            if mission == 3 {
                network(&mut w, 0, 1, 50.0);
                network(&mut boosted, 0, 1, 50.0);
            }
            let state = if mission == 0 { None } else { Some(states(&w, target)[0]) };
            assert!(
                aoww_core::sim::operative_missions::operative_mission_daily_effect(&boosted, CountryId(0), 0, mission, target, state).0
                    > aoww_core::sim::operative_missions::operative_mission_daily_effect(&w, CountryId(0), 0, mission, target, state).0,
                "{key}"
            );
        }
    }
}
