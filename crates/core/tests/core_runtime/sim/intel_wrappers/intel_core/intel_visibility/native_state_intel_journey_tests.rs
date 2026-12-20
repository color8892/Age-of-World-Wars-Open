//! Controlled native focus/event journey with explicit midcampaign prerequisites.
use aoww_core::sim::{Command, CountryId, LineKind, WarMode, World, template_of};
use aoww_core::testkit::scenarios::completed_focus;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::state_scope_trigger;
use aoww_core::testkit::{profile_phase, profile_pool_install, profile_test};
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;

fn complete_prereq_fixture(w: &mut World, owner: u16, tree: usize, index: usize, depth: usize) {
    assert!(depth < 64, "focus prerequisite cycle");
    let c = owner as usize;
    if w.focus.done[c][index] {
        return;
    }
    let focus = &w.st.focus.trees[tree].focuses[index];
    let groups = focus.prerequisites.clone();
    let exclusive = focus.exclusive.clone();
    for group in groups {
        if group.iter().any(|&i| w.focus.done[c][i as usize]) {
            continue;
        }
        let &selected = group.first().expect("native focus prerequisite group must not be empty");
        complete_prereq_fixture(w, owner, tree, selected as usize, depth + 1);
    }
    assert!(!exclusive.iter().any(|&i| w.focus.done[c][i as usize]), "mid-campaign prerequisite choices conflict");
    w.focus.done[c][index] = true;
}

fn native_id(w: &World, id: &str) -> u32 {
    w.st.events.events.iter().position(|event| event.id.eq_ignore_ascii_case(id)).expect("native event must load") as u32
}

fn pending_header_roundtrip(w: &World, label: &'static str) -> World {
    let _profile = profile_phase("journey.pending_header");
    let _label = profile_phase(label);
    let path = aoww_core::testkit::TempSave::new("ita-pending");
    {
        let _phase = profile_phase("journey.pending_header.save");
        aoww_core::sim::save_state::save_to(w, &path).expect("complete Header while actual native event is pending");
    }
    let raw = {
        let _phase = profile_phase("journey.pending_header.read");
        aoww_core::save::read(&path).unwrap()
    };
    let mut out = {
        let _phase = profile_phase("journey.pending_header.clone");
        w.clone()
    };
    {
        let _phase = profile_phase("journey.pending_header.load_complete");
        aoww_core::testkit::load_complete(&mut out, raw.clone()).expect("actual pending-event Header reader");
    }
    {
        let _phase = profile_phase("journey.pending_header.assert");
        assert_eq!(
            out.event_queue.pending_hourly_events, w.event_queue.pending_hourly_events,
            "actual deadlines, identities and FROM survive"
        );
        assert_eq!(out.event_queue.player_events, w.event_queue.player_events, "actual queued player options survive");
        assert_eq!(aoww_core::sim::world_day::checksum(&out), aoww_core::sim::world_day::checksum(w));
        assert_eq!(aoww_core::testkit::world_bytes(&out), aoww_core::testkit::world_bytes(w));
    }
    {
        let _phase = profile_phase("journey.pending_header.resave");
        aoww_core::sim::save_state::save_to(&out, &path).unwrap();
    }
    {
        let _phase = profile_phase("journey.pending_header.compare");
        assert_eq!(aoww_core::save::read(&path).unwrap(), raw, "all Header/state bytes including event-source provenance survive");
    }
    {
        let _phase = profile_phase("journey.pending_header.remove");
    }
    out
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "about 20 minutes in the iterate profile (64 simulated days on the real world); run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn ita_focus_event_produces_state_intel_and_holder_change_survives_header_one_eight() {
    let _profile = profile_test(
        "sim::intel_visibility::tests::native_state_intel_journey_tests::ita_focus_event_produces_state_intel_and_holder_change_survives_header_one_eight",
    );
    let setup = profile_phase("journey.setup");
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native world required");
    drop(setup);
    let ita = data.tag("ITA").expect("native ITA");
    let c = ita as usize;
    assert!(
        w.st.installed_dlcs.contains("By Blood Alone") && w.st.installed_dlcs.contains("La Resistance"),
        "required native DLC branches"
    );
    // Native constructor deliberately leaves focus_done empty. Run the ordinary
    // daily scheduler to initialize it, before writing this explicit mid-campaign fixture.
    w.focus.manual.fill(true);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::SetHumanCountry { owner: CountryId(ita) }),
            Command::Country(aoww_core::sim::CountryCommand::ManualFocus { owner: CountryId(ita) }),
        ],
    );
    {
        let _phase = profile_phase("journey.initialize_focus");
        aoww_core::sim::world_day::step_day(&mut w);
    }
    let tree = w.focus.tree[c].expect("ITA native focus tree after actual daily initialization");
    assert_eq!(w.focus.done[c].len(), w.st.focus.trees[tree].focuses.len(), "normal focuses() initialized the active native tree");
    let focuses = &w.st.focus.trees[tree].focuses;
    let chosen = focuses.iter().position(|f| f.id == "ITA_defy_the_duce").expect("native focus");
    let south = focuses.iter().position(|f| f.id == "ITA_the_southern_farmlands").expect("native prerequisite");
    // Explicit mid-campaign fixture: one completed prerequisite chain; no reward/effect
    // or mafia attachment is injected. Unrelated AI focuses are held manual.
    complete_prereq_fixture(&mut w, ita, tree, south, 0);
    w.focus.manual.fill(true);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::SetHumanCountry { owner: CountryId(ita) }),
            Command::Country(aoww_core::sim::CountryCommand::ManualFocus { owner: CountryId(ita) }),
        ],
    );
    assert!(
        aoww_core::sim::world_technology::focus_available(&w, CountryId(ita), chosen as u16),
        "fixture must be legally selectable via the real focus gate"
    );
    assert_eq!(
        w.st.focus.trees[tree].focuses[chosen]
            .available
            .as_ref()
            .map_or(Some(true), |condition| aoww_core::script::conditions::trigger(&w, condition, ita)),
        Some(true),
        "selected native availability must resolve true, not merely be player-selectable Unknown"
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::StartFocus { owner: CountryId(ita), focus: chosen as u16 })],
    );
    assert_eq!(w.focus.current[c], Some((chosen as u16, 0)), "actual player focus command starts");
    let days = w.st.focus.trees[tree].focuses[chosen].days;
    assert!(days > 0);
    // Simulate already-invested mid-campaign focus time, after the real start command.
    w.focus.current[c] = Some((chosen as u16, days - 1));
    let focus_day = w.day;
    {
        let _phase = profile_phase("journey.complete_focus");
        aoww_core::sim::world_day::step_day(&mut w);
    }
    assert!(completed_focus(&w, ita, "ITA_defy_the_duce"), "actual daily focus completion is required");
    let civil = native_id(&w, "BBA_italy_civil_war.300");
    let mafia = native_id(&w, "BBA_italy_democratic_events.03");
    let scheduled: Vec<_> =
        w.event_queue.pending_hourly_events.iter().filter(|&&(_, event, owner, _)| event == mafia && owner == ita).copied().collect();
    assert_eq!(scheduled.len(), 1, "actual focus must schedule the native mafia event exactly once");
    // focuses() runs after hours(), whose final clock is (focus_day+1)*24.
    // random_days=15 samples integer hours in [0,360), not an inclusive 15th day.
    let completion_hour = (focus_day as u64 + 1) * 24;
    let due = scheduled[0].0;
    assert!(due >= completion_hour + 40 * 24 && due < completion_hour + 55 * 24, "unexpected exact original 40+0..15 day schedule: {due}");
    assert!(due > w.day as u64 * 24);
    w = pending_header_roundtrip(&w, "focus-produced-delay");
    let mut chose_civil = false;
    let mut reached_mafia = false;
    let wait = profile_phase("journey.wait_for_event");
    for _ in 0..64 {
        assert!(
            w.alive[c],
            "native event recipient ceased to exist before delivery: day={} due={} chose_civil={} human={:?} manual={} pending={:?}",
            w.day,
            due,
            chose_civil,
            w.session.human_country,
            w.focus.manual[c],
            w.event_queue.pending_hourly_events.iter().filter(|&&(_, event, _, _)| event == mafia).collect::<Vec<_>>()
        );
        assert!(w.focus.manual[c], "native player event recipient switched to AI: day={} chose_civil={}", w.day, chose_civil);
        if let Some(&(event, from)) = w.event_queue.player_events[c].front() {
            if event == civil {
                assert!(!chose_civil, "duplicate civil war event");
                assert!(
                    aoww_core::testkit::scenarios::event_choices(&mut w, event, ita, from).contains(&0),
                    "native civil war choice must be selectable"
                );
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[Command::Country(aoww_core::sim::CountryCommand::EventChoice { owner: CountryId(ita), option: 0 })],
                );
                assert!(
                    !w.event_queue.player_events[c].front().is_some_and(|&(next, _)| next == civil),
                    "actual civil-war choice consumed"
                );
                assert_eq!(w.session.human_country, Some(ita), "ITA remains the active player after the civil-war choice");
                chose_civil = true;
                assert!(
                    w.event_queue.pending_hourly_events.iter().any(|&(h, event, owner, _)| h == due && event == mafia && owner == ita),
                    "civil war must preserve the actual scheduled event"
                );
                // This is an event-producer witness, not an unattended civil-war
                // campaign. Give the real player forces a formal capital defense
                // order; no positions, strengths, AI switches or deadlines change.
                let capital = w.capital[c];
                assert!(w.st.land[capital.index()] && w.controller[capital.index()] == ita);
                let defenders = w
                    .divisions
                    .iter()
                    .filter(|d| {
                        d.owner == ita
                            && d.strength > 0
                            && !aoww_core::sim::naval_invasion::division_at_sea(&w, d.id)
                            && !division_in_airborne_transit(&w, d.id)
                            && template_of(&w.training_state.templates, d).is_some_and(|t| !t.is_army_hq)
                    })
                    .map(|d| d.id)
                    .collect::<Vec<_>>();
                assert!(!defenders.is_empty(), "native civil-war choice must leave physical player defenders");
                assert!(
                    aoww_core::sim::battle_plan::preview_battle_plan_path(
                        &w,
                        CountryId(ita),
                        LineKind::AreaDefense,
                        &[capital.raw()],
                        None
                    )
                    .is_ok()
                );
                let plan = w.army_command.next_plan_id;
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[
                        Command::BattlePlan(aoww_core::sim::BattlePlanCommand::CreateBattlePlan {
                            owner: CountryId(ita),
                            kind: LineKind::AreaDefense,
                            points: vec![capital.raw()],
                            divisions: defenders.clone(),
                            parent: None,
                        }),
                        Command::BattlePlan(aoww_core::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(ita), execute: true }),
                    ],
                );
                let defense = w
                    .army_command
                    .battle_plans
                    .iter()
                    .find(|p| p.id == plan && p.owner == ita)
                    .expect("formal player capital-defense plan");
                assert!(defense.active && defense.kind == LineKind::AreaDefense && defense.path == [capital]);
                assert_eq!(defense.divisions.len(), defenders.len());
                w = pending_header_roundtrip(&w, "civil-war-pending-delay");
            } else if event == mafia {
                reached_mafia = true;
                break;
            } else {
                panic!("unexpected intervening player event: {}", w.st.events.events[event as usize].id);
            }
        }
        assert!(
            w.event_queue.player_events[c].is_empty(),
            "the player must answer each visible event before advancing: {:?}",
            w.event_queue.player_events[c]
        );
        assert!(
            w.intel.operative_event_state.player_events.iter().all(|e| e.recipient != ita),
            "this producer witness cannot advance past an unanswered operative event"
        );
        {
            let _phase = profile_phase("journey.wait_day");
            aoww_core::sim::world_day::step_day(&mut w);
        }
    }
    drop(wait);
    assert!(
        chose_civil && reached_mafia,
        "formal civil war and scheduled player mafia event must both be reached: chose_civil={} reached_mafia={} day={} due={} alive={} human={:?} manual={} pending={:?} choices={:?} aware={}",
        chose_civil,
        reached_mafia,
        w.day,
        due,
        w.alive[c],
        w.session.human_country,
        w.focus.manual[c],
        w.event_queue.pending_hourly_events.iter().filter(|&&(_, event, _, _)| event == mafia).collect::<Vec<_>>(),
        w.event_queue.player_events[c],
        w.script_vars.flags[c].contains("ITA_country_is_aware_of_mafia_flag")
    );
    let controller_is_italian = script("controller={ original_tag=ITA }");
    let state = [115_u32, 117, 156]
        .into_iter()
        .filter_map(|id| aoww_core::script::state_by_id(&w, id))
        .find(|&index| state_scope_trigger(&w, &controller_is_italian, ita, index) == Some(true))
        .expect("native event needs Sicily, Campania or Calabria priority state; random fallback is outside this witness");
    let holder = aoww_core::sim::world_map_state::state_holder(&w, state);
    let observer = (0..w.st.n_countries)
        .map(|i| i as u16)
        .find(|&candidate| {
            candidate != holder
                && w.alive[candidate as usize]
                && w.wars.at_war(candidate, holder)
                && !aoww_core::sim::world_autonomy::is_ally(&w, candidate, holder)
        })
        .expect("native civil war must supply a living observer hostile to the actual holder");
    assert!(!w.state_grid.state_dynamic_mods[state].contains("ITA_mafia_on_the_rise"), "no pre-existing attachment in fixture");
    let before_country = aoww_core::sim::intel_visibility::country_intel(&w, observer, holder);
    let before_state = aoww_core::sim::intel_visibility::state_intel(&w, observer, state).unwrap();
    assert_eq!(before_state, before_country, "no prior local disclosure source in selected state");
    let (event, from) = *w.event_queue.player_events[c].front().unwrap();
    assert_eq!(event, mafia);
    assert!(aoww_core::testkit::scenarios::event_choices(&mut w, event, ita, from).contains(&0), "native mafia option must be selectable");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::EventChoice { owner: CountryId(ita), option: 0 })],
    );
    assert!(!w.event_queue.player_events[c].front().is_some_and(|&(next, _)| next == mafia), "actual mafia choice consumed");
    assert!(
        w.state_grid.state_dynamic_mods[state].contains("ITA_mafia_on_the_rise"),
        "focus scheduled event option must attach native source to the actual priority state"
    );
    let after = aoww_core::sim::intel_visibility::state_intel(&w, observer, state).unwrap();
    let mut changed = false;
    for i in 0..4 {
        if before_country.modifier_valid[i] {
            let expected = (before_country.levels[i] + 25.0).clamp(0.0, w.st.intel_data.visibility.country_maximums[i]);
            assert_eq!(after.levels[i], expected, "native .25 gives exactly 25 percentage points under engine cap");
            changed |= expected > before_country.levels[i];
        }
    }
    assert!(changed, "native observer needs a non-saturated valid category");
    assert_eq!(
        aoww_core::sim::intel_visibility::country_intel(&w, observer, holder),
        before_country,
        "state-local data does not modify national intel"
    );
    // Explicit legal-occupation boundary fixture: change the already-existing capital
    // controller after the real producer. This isolates query semantics; it does not
    // claim an actual battle/capture command was executed.
    let legal_owner = w.state_owner[state];
    let capital = w.st.states[state].capital;
    w.controller[capital as usize] = aoww_types::CountryId(observer);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, state), observer);
    assert_eq!(w.state_owner[state], legal_owner);
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, observer, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, observer, observer)
    );
    let new_base = aoww_core::sim::intel_visibility::country_intel(&w, holder, observer);
    let new_local = aoww_core::sim::intel_visibility::state_intel(&w, holder, state).unwrap();
    for i in 0..4 {
        if new_base.modifier_valid[i] {
            assert_eq!(new_local.levels[i], (new_base.levels[i] + 25.0).clamp(0.0, w.st.intel_data.visibility.country_maximums[i]));
        }
    }
    let final_header = profile_phase("journey.final_header");
    let path = aoww_core::testkit::TempSave::new("ita-local-intel");
    {
        let _phase = profile_phase("journey.final_header.save");
        aoww_core::sim::save_state::save_to(&w, &path).expect("full Header with produced state attachment");
    }
    let raw = {
        let _phase = profile_phase("journey.final_header.read");
        aoww_core::save::read(&path).unwrap()
    };
    {
        let _phase = profile_phase("journey.final_header.remove");
    }
    let mut loaded = {
        let _phase = profile_phase("journey.final_header.clone");
        w.clone()
    };
    {
        let _phase = profile_phase("journey.final_header.load_complete");
        aoww_core::testkit::load_complete(&mut loaded, raw).expect("full validated actual reader");
    }
    {
        let _phase = profile_phase("journey.final_header.assert");
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
        assert_eq!(
            aoww_core::sim::intel_visibility::state_intel(&w, holder, state),
            aoww_core::sim::intel_visibility::state_intel(&loaded, holder, state)
        );
    }
    drop(final_header);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    {
        let _phase = profile_phase("threads.1");
        profile_pool_install(&one, || {
            let _day = profile_phase("journey.continuation_day");
            let _one = profile_phase("journey.continuation_day.1");
            aoww_core::sim::world_day::step_day(&mut w)
        });
    }
    {
        let _phase = profile_phase("threads.8");
        profile_pool_install(&eight, || {
            let _day = profile_phase("journey.continuation_day");
            let _eight = profile_phase("journey.continuation_day.8");
            aoww_core::sim::world_day::step_day(&mut loaded)
        });
    }
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, holder, state),
        aoww_core::sim::intel_visibility::state_intel(&loaded, holder, state)
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}
