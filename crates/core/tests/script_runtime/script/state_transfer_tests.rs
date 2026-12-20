//! Real-data regression cases for state ownership, occupation and the MR pact.
use crate::sim::Command;
use crate::sim::CountryId;
use crate::sim::WarMode;
use aoww_core::script::contract::roll_random_events;
use aoww_core::script::test_runtime::fire_hourly_events;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::complete_focus_by_id;
use aoww_core::testkit::scenarios::completed_focus;
use aoww_core::testkit::scenarios::fire_events;

const EASTERN_POLAND: [u32; 8] = [89, 91, 93, 94, 95, 96, 97, 784];

use crate::testkit::script;
use aoww_core::testkit::diplomacy::check_capitulations;

fn answer(w: &mut World, country: u16, id: &str, option: u16) {
    let e = w.st.events.index[id];
    assert_eq!(w.event_queue.player_events[country as usize].front().map(|p| p.0), Some(e), "expected {id}");
    let _ = crate::sim::world_commands::apply_commands(
        w,
        &[Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(country), option })],
    );
}

fn fire_queued(w: &mut World, country: u16, id: &str) {
    let e = w.st.events.index[id];
    let hour = w.event_queue.pending_hourly_events.iter().find(|p| p.1 == e && p.2 == country).expect("scripted hourly event").0;
    w.day = (hour / 24) as u32;
    fire_hourly_events(w, hour);
}

fn sign_pact(w: &mut World, ger: u16, sov: u16) {
    w.focus.manual[ger as usize] = true;
    w.focus.manual[sov as usize] = true;
    let tree = w.st.focus_tree[ger as usize].unwrap();
    // Direct World::new fixtures have not run the daily focus initialization.
    w.focus.done[ger as usize] = vec![false; w.st.focus.trees[tree].focuses.len()];
    // Skip focus prerequisites/time, but execute the installed focus's reward.
    complete_focus_by_id(w, ger, "GER_molotov_ribbentrop_pact");
    assert!(completed_focus(w, ger, "GER_molotov_ribbentrop_pact"));
    assert!(w.event_queue.pending_hourly_events.iter().any(|p| p.1 == w.st.events.index["germany.11"] && p.2 == sov));
    fire_queued(w, sov, "germany.11");
    answer(w, sov, "germany.11", 0);
    assert_eq!(crate::script::conditions::trigger(w, &script("has_global_flag = sov_yes_pact"), ger), Some(true));
    fire_queued(w, ger, "germany.12");
    answer(w, ger, "germany.12", 0);
}

fn conquer_poland(w: &mut World, ger: u16, pol: u16) {
    w.wars.declare(ger, pol);
    for i in 0..w.st.states.len() {
        if w.state_owner[i] == pol {
            for &p in &w.st.states[i].provinces {
                if w.st.is_land(p as usize) {
                    w.controller[p as usize] = aoww_types::CountryId(ger);
                }
            }
        }
    }
    // Use the actual capitulation/ownership path rather than setting owners.
    check_capitulations(w);
    assert!(!w.alive[pol as usize]);
}

fn offer_partition(w: &mut World, ger: u16) {
    let e = w.st.events.index["germany.14"];
    assert_eq!(crate::script::conditions::trigger(w, w.st.events.events[e as usize].trigger.as_ref().unwrap(), ger), Some(true));
    let interval = w.st.defines.event_process_offset.max(1);
    // Exercise random-event polling; isolate unrelated campaign events.
    for _ in 0..128 {
        w.day += 1;
        roll_random_events(w);
        w.event_queue.pending_events.retain(|p| p.1 == e && p.2 == ger);
        if !w.event_queue.pending_events.is_empty() {
            break;
        }
    }
    assert!(!w.event_queue.pending_events.is_empty(), "germany.14 should poll within 128 days (interval {interval})");
    fire_events(w);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_mr_pact_focus_events_transfer_whole_states_and_survive_save() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, sov, pol) = (data.tag("GER").unwrap(), data.tag("SOV").unwrap(), data.tag("POL").unwrap());
    sign_pact(&mut w, ger, sov);
    let event = w.st.events.index["germany.14"];
    assert_eq!(crate::script::conditions::trigger(&w, w.st.events.events[event as usize].trigger.as_ref().unwrap(), ger), Some(false));
    conquer_poland(&mut w, ger, pol);
    let before = w.controller.clone();
    let owners = w.state_owner.clone();
    let buildings = (w.buildings.state_civ.clone(), w.buildings.state_mil.clone(), w.buildings.state_dock.clone());
    offer_partition(&mut w, ger);
    answer(&mut w, ger, "germany.14", 0);
    let mut transferred = Vec::new();
    for id in EASTERN_POLAND {
        let i = crate::script::state_by_id(&w, id).unwrap();
        assert_eq!(w.state_owner[i], sov, "state {id}");
        for &p in &w.st.states[i].provinces {
            if w.st.is_land(p as usize) {
                assert_eq!(w.controller[p as usize], sov, "province {p} in state {id}");
                transferred.push(p as usize);
            }
        }
    }
    for (p, &old) in before.iter().enumerate() {
        if !transferred.contains(&p) {
            assert_eq!(w.controller[p], old, "unrelated province {p}");
        }
    }
    for (i, &old) in owners.iter().enumerate() {
        if !EASTERN_POLAND.contains(&w.st.states[i].id) {
            assert_eq!(w.state_owner[i], old);
        }
    }
    assert_eq!((w.buildings.state_civ.clone(), w.buildings.state_mil.clone(), w.buildings.state_dock.clone()), buildings);
    assert!(w.event_queue.pending_hourly_events.iter().any(|p| p.1 == w.st.events.index["germany.15"] && p.2 == sov));
    assert!(!transferred.is_empty());
    let path = std::path::Path::new("target/test_saves").join(format!("mr-partition-{}.aoww", std::process::id()));
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = crate::testkit::real_world(WarMode::None).unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.state_owner, w.state_owner);
    assert_eq!(loaded.controller, w.controller);
    assert_eq!(loaded.event_queue.pending_events, w.event_queue.pending_events);
    assert_eq!(loaded.event_queue.pending_hourly_events, w.event_queue.pending_hourly_events);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_mr_pact_rejection_keeps_polish_states() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, sov, pol) = (data.tag("GER").unwrap(), data.tag("SOV").unwrap(), data.tag("POL").unwrap());
    sign_pact(&mut w, ger, sov);
    conquer_poland(&mut w, ger, pol);
    offer_partition(&mut w, ger);
    let before = (w.state_owner.clone(), w.controller.clone());
    answer(&mut w, ger, "germany.14", 1);
    assert_eq!((w.state_owner.clone(), w.controller.clone()), before);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_global_flag = sov_yes_pact"), ger), Some(false));
    assert!(w.event_queue.pending_hourly_events.iter().any(|p| p.1 == w.st.events.index["germany.16"] && p.2 == sov));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_mr_pact_honors_lithuanian_vilnius_exception() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, sov, pol, lit) = (data.tag("GER").unwrap(), data.tag("SOV").unwrap(), data.tag("POL").unwrap(), data.tag("LIT").unwrap());
    sign_pact(&mut w, ger, sov);
    conquer_poland(&mut w, ger, pol);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_global_flag = LIT_gets_vilnius"), ger);
    offer_partition(&mut w, ger);
    answer(&mut w, ger, "germany.14", 0);
    for id in EASTERN_POLAND {
        let i = crate::script::state_by_id(&w, id).unwrap();
        let expected = if id == 784 { lit } else { sov };
        assert_eq!(w.state_owner[i], expected, "state {id}");
        assert!(w.st.states[i].provinces.iter().all(|&p| !w.st.is_land(p as usize) || w.controller[p as usize] == expected));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_mr_pact_requests_allied_occupier_approval_before_transfer() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, sov, pol, hun) = (data.tag("GER").unwrap(), data.tag("SOV").unwrap(), data.tag("POL").unwrap(), data.tag("HUN").unwrap());
    sign_pact(&mut w, ger, sov);
    conquer_poland(&mut w, ger, pol);
    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.diplomacy.factions.leader[hun as usize] = Some(ger);
    w.focus.manual[hun as usize] = true;
    for id in EASTERN_POLAND {
        let i = crate::script::state_by_id(&w, id).unwrap();
        for &p in &w.st.states[i].provinces {
            if w.st.is_land(p as usize) {
                w.controller[p as usize] = aoww_types::CountryId(hun);
            }
        }
    }
    offer_partition(&mut w, ger);
    answer(&mut w, ger, "germany.14", 0);
    for id in EASTERN_POLAND {
        assert_eq!(w.state_owner[crate::script::state_by_id(&w, id).unwrap()], ger);
    }
    assert!(w.event_queue.pending_hourly_events.iter().any(|p| p.1 == w.st.events.index["germany.1002"] && p.2 == hun));
    fire_queued(&mut w, hun, "germany.1002");
    answer(&mut w, hun, "germany.1002", 0);
    for id in EASTERN_POLAND {
        let i = crate::script::state_by_id(&w, id).unwrap();
        assert_eq!(w.state_owner[i], sov, "state {id}");
        assert!(w.st.states[i].provinces.iter().all(|&p| !w.st.is_land(p as usize) || w.controller[p as usize] == sov));
    }
}

#[test]
fn state_effect_loops_distinguish_owned_controlled_and_their_intersection() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let ours: Vec<usize> = w.state_owner.iter().enumerate().filter(|&(_, &c)| c == ger).map(|(i, _)| i).take(2).collect();
    let occupied = w.state_owner.iter().position(|&c| c == pol).unwrap();
    let lost = ours[0];
    let held = ours[1];
    w.controller[w.st.states[lost].capital as usize] = aoww_types::CountryId(pol);
    w.controller[w.st.states[occupied].capital as usize] = aoww_types::CountryId(ger);
    for i in [lost, held, occupied] {
        w.script_vars.state_flags[i].insert("loop_probe".into());
    }
    for (key, expected) in [
        ("every_owned_state", vec![lost, held]),
        ("every_controlled_state", vec![held, occupied]),
        ("random_owned_state", vec![lost]),
        ("random_controlled_state", vec![occupied]),
        ("random_owned_controlled_state", vec![held]),
    ] {
        let extra = match key {
            "random_owned_state" => format!("state = {}", w.st.states[lost].id),
            "random_controlled_state" => format!("state = {}", w.st.states[occupied].id),
            _ => String::new(),
        };
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("{key} = {{ limit = {{ has_state_flag = loop_probe {extra} }} set_state_flag = {key} }}")),
            ger,
        );
        let actual: Vec<_> = [lost, held, occupied].into_iter().filter(|&i| w.script_vars.state_flags[i].contains(key)).collect();
        assert_eq!(actual, expected, "{key} must use ownership and/or occupation as named");
    }
}
