//! Native OOB + formal player command journey; explicit midcampaign agency,
//! established-network, target manual/Hold orders and completion-calendar
//! fixtures, not untouched1936 or natural enemy-AI response acceptance.
use super::*;
use crate::sim::{AirMission, Command, WarMode};
use std::collections::BTreeSet;

fn execute(w: &mut World, rt: &mut Runtime, owner: u16, id: &str, action: Action) -> (ActionRequest, Value) {
    let request = ActionRequest { command_id: id.into(), player_revision: rt.revision, action };
    let receipt = rt.execute(w, owner, &request).expect("formal native player action must be admissible");
    assert_eq!(receipt["accepted"], true);
    (request, receipt)
}
fn bytes(w: &World) -> Vec<u8> {
    let path = crate::testkit::TempSave::new("native-covert");
    crate::sim::save_state::save_to(w, &path).expect("complete current Header writer must accept native coordinated journey");
    crate::save::read(&path).unwrap()
}
fn same(a: &World, b: &World) {
    assert_eq!(crate::sim::world_day::checksum(a), crate::sim::world_day::checksum(b));
    let left = bytes(a);
    let right = bytes(b);
    assert!(left == right, "complete Header/state differs1/8: {} vs {} bytes", left.len(), right.len());
}
fn reload(w: &World) -> World {
    let before = bytes(w);
    let mut loaded = w.clone();
    crate::testkit::load_complete(&mut loaded, before.clone()).expect("complete current Header reader must accept native pending/result");
    let after = bytes(&loaded);
    assert!(before == after, "Header roundtrip differs: {} vs {} bytes", before.len(), after.len());
    loaded
}
fn result(w: &World, owner: u16) -> Value {
    let rows = aoww_core::sim::intel_operation_effects::coordinated_strike_results(w, CountryId(owner));
    assert_eq!(rows.len(), 1, "one formal operation, no fabricated strike result");
    rows[0].clone()
}
fn replay(w: &mut World, owner: u16, request: &ActionRequest, receipt: &Value) {
    let before = bytes(w);
    let mut rt = Runtime::from_world(w);
    assert_eq!(&rt.execute(w, owner, request).unwrap(), receipt);
    let after = bytes(w);
    assert!(before == after, "saved receipt replay must not relaunch or debit: {} vs {} bytes", before.len(), after.len());
}

#[test]
// 141 s in the 2026-11-01 nextest timing; slow-tests implies real-data-tests.
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "long real-data 1/8-thread journey; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn native_ger_eng_coordinated_player_paid_attack_pending_result_header_one_eight() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("actual native all-DLC map/catalog/OOB required; never skip");
    let owner = data.tag("GER").unwrap();
    let target = data.tag("ENG").unwrap();
    let c = owner as usize;
    let op = w.st.intel_data.operations.iter().position(|d| d.id == "operation_coordinated_strike").expect("native coordinated operation");
    let def = w.st.intel_data.operations[op].clone();
    let native_definition = format!("{def:?}");
    assert_eq!((def.operatives, def.network_strength, def.days, def.covert_attacks), (2, 70, 3, 12));
    let native_wings = w.air.wings.iter().filter(|a| a.owner == owner && a.count > 0).map(|a| a.id).collect::<BTreeSet<_>>();
    let native_ships = w.naval.runtime.active_ships().filter(|s| s.owner == target).map(|s| s.id.0).collect::<BTreeSet<_>>();
    assert!(!native_wings.is_empty() && !native_ships.is_empty());
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) }),
            Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(owner) }),
        ],
    );
    w.training_state.recruit_manual[c] = true;
    w.production.build_manual[c] = true;
    w.production.production_manual[c] = true;
    w.research.tech_manual[c] = true;
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut rt = Runtime::from_world(&w);
    execute(&mut w, &mut rt, owner, "covert-agency", Action::AgencyCreate);
    let duration = w.st.defines.agency_creation_days;
    assert!(duration > 0);
    w.people.agency[c].as_mut().unwrap().creation_days = duration - 1; // Explicit near-complete agency fixture.
    one.install(|| crate::sim::world_day::try_step_day(&mut w)).unwrap();
    assert!(w.people.agency[c].as_ref().unwrap().created);
    execute(&mut w, &mut rt, owner, "covert-upgrade", Action::AgencyUpgrade { upgrade: "upgrade_training_centers".into() });
    let duration = w.st.defines.agency_upgrade_days;
    assert!(duration > 0);
    w.people.agency[c].as_mut().unwrap().building.as_mut().unwrap().1 = duration - 1; // Native upgrade, actual budget/preflight.
    one.install(|| crate::sim::world_day::try_step_day(&mut w)).unwrap();
    for slot in [0, 1] {
        execute(&mut w, &mut rt, owner, &format!("covert-recruit-{slot}"), Action::OperativeRecruit { slot });
        let agent = w.people.agency[c].as_mut().unwrap().operatives.iter_mut().find(|a| a.slot == slot).unwrap();
        assert!(!agent.ready);
        agent.days_left = 1; // No identity, skills or outcome fabrication.
    }
    one.install(|| crate::sim::world_day::try_step_day(&mut w)).unwrap();
    assert!(
        [0, 1].iter().all(|slot| w.people.agency[c]
            .as_ref()
            .unwrap()
            .operatives
            .iter()
            .any(|a| a.slot == *slot && a.ready && a.captured.is_none()))
    );
    // Explicit established geographic network; no claim of natural1936 growth.
    crate::testkit::completed_network_fixture(&mut w, CountryId(owner), target, &[]);
    assert!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(owner), target) >= 70);
    let (root, _) = crate::pdx::parse("create_wargoal = { type = annex_everything target = ENG }");
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&root, &Default::default()), owner); // Legal midcampaign political prerequisite.
    assert!(aoww_core::sim::wargoals::has_usable_wargoal(&w, CountryId(owner), target));
    let display = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &w,
        &crate::query::take_snapshot(&crate::query::RULES, &w),
        owner,
        Some(target),
    );
    assert!(display.operations.iter().any(|o| o.index == op), "native operation must be visible through the actual public player panel");

    // Test setup may inspect actual target-owned physical positions, not expose
    // them through the foreign player's query. No OOB port is assumed current.
    let target_positions = crate::query::app::naval_ship_positions(&crate::query::RULES, &w, target);
    let holdable = target_positions
        .iter()
        .filter(|p| native_ships.contains(&p.ship))
        .filter_map(|p| p.fleet)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|&fleet| {
            let ships = target_positions.iter().filter(|p| p.fleet == Some(fleet)).collect::<Vec<_>>();
            let port = ships.first().and_then(|p| p.physical_port);
            port.is_some()
                && ships.iter().all(|p| p.physical_port == port)
                && crate::query::client::player_operation_validate(
                    &crate::query::RULES,
                    &w,
                    &Command::AirNavy(crate::sim::AirNavyCommand::SetFleetHold { owner: CountryId(target), fleet_id: fleet, stay: true }),
                )
                .is_ok()
        })
        .collect::<BTreeSet<_>>();
    let ports = target_positions
        .iter()
        .filter(|p| native_ships.contains(&p.ship) && p.fleet.is_some_and(|f| holdable.contains(&f)))
        .filter_map(|p| p.physical_port)
        .collect::<BTreeSet<_>>();
    assert!(!ports.is_empty(), "normal setup must retain real native port occupants");
    let target_states = ports.iter().filter_map(|&p| data.states.iter().position(|s| s.provinces.contains(&p))).collect::<BTreeSet<_>>();
    let regions = target_states
        .iter()
        .filter_map(|&s| w.st.state_air_zone.get(s).copied())
        .filter(|&r| (r as usize) < w.st.num_air_zones)
        .collect::<BTreeSet<_>>();
    let bases = (0..data.states.len())
        .filter(|&s| crate::sim::world_map_state::state_holder(&w, s) == owner && w.buildings.state_air_base[s] > 0)
        .collect::<Vec<_>>();
    // Select only actual named OOB batches with positive naval payload before
    // spending the bounded geographic probes on bases/regions. Fighters and
    // payload-less bombers must not exhaust the fixture before naval aircraft.
    let candidates = native_wings
        .iter()
        .copied()
        .filter(|&wing| {
            w.air.air_service.aircraft_service.wing_assignment(wing).is_some_and(|a| {
                a.named.iter().any(|(&model, &count)| {
                    count > 0
                        && ["naval_strike_attack", "naval_strike_targetting"].iter().all(|key| {
                            aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, model, AirMission::PortStrike, key)
                                .is_some_and(|v| v.is_finite() && v > 0.0)
                        })
                })
            })
        })
        .collect::<Vec<_>>();
    assert!(!candidates.is_empty(), "native OOB must contain identifiable aircraft with actual positive naval payload");
    // A deterministic geometry heuristic orders probes only. The original
    // handlers still decide actual range, basing, payload and fuel eligibility.
    // Visit every physical wing at a near approach before distant combinations.
    let map = crate::query::app::map_geometry(&w);
    let mut approaches = Vec::new();
    for &base in &bases {
        let state = &data.states[base];
        let capital = crate::query::app::state_capital(&w, base).expect("native base state capital");
        let Some(location) = map.air_base_in_state(state.id, &state.provinces, capital) else {
            continue;
        };
        for &region in &regions {
            let distance = target_states
                .iter()
                .filter(|&&s| w.st.state_air_zone.get(s) == Some(&region))
                .filter_map(|&s| crate::query::app::state_capital(&w, s).and_then(|p| map.centroid.get(p as usize)))
                .map(|&(x, y)| {
                    let width = map.width.max(1) as f64;
                    let dx = (f64::from(location.position.0) - f64::from(x)).abs().rem_euclid(width);
                    let dx = dx.min(width - dx);
                    let dy = f64::from(location.position.1) - f64::from(y);
                    dx * dx + dy * dy
                })
                .min_by(f64::total_cmp);
            if let Some(distance) = distance {
                approaches.push((distance, base, region));
            }
        }
    }
    approaches.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    assert!(!approaches.is_empty(), "native source/target geometry required");
    // Read-only clones use the actual command handlers for candidate admission;
    // only the chosen rebase/mission are then sent through real player Runtime.
    let mut choice = None;
    let mut attempts = 0usize;
    let mut errors = Vec::new();
    'search: for &(_, base, region) in &approaches {
        for &wing in &candidates {
            attempts += 1;
            assert!(attempts <= 512, "bounded native source search exhausted; candidates={candidates:?} last errors={errors:?}");
            let mut probe = w.clone();
            let _ = crate::sim::world_commands::apply_commands(
                &mut probe,
                &[Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing {
                    owner: CountryId(owner),
                    wing_id: wing,
                    new_base_state: base as u16,
                })],
            );
            if probe.air.wings.iter().find(|a| a.id == wing).unwrap().base_state as usize != base {
                if errors.len() < 8 {
                    errors.push((wing, base, region, "real rebase command refused".to_string()));
                }
                continue;
            }
            if let Some(error) = aoww_core::sim::air_operations::air_mission_order_error(
                &probe,
                CountryId(owner),
                wing,
                AirMission::PortStrike,
                Some(region),
            ) {
                if errors.len() < 8 {
                    errors.push((wing, base, region, error.to_string()));
                }
                continue;
            }
            let _ = crate::sim::world_commands::apply_commands(
                &mut probe,
                &[Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
                    owner: CountryId(owner),
                    wing_id: wing,
                    mission: AirMission::PortStrike,
                    target_zone: Some(region),
                })],
            );
            match aoww_core::sim::intel_operation_effects::can_prepare_coordinated_strike(
                &probe,
                CountryId(owner),
                op,
                target,
                &[0, 1],
                region,
                wing,
                AirMission::PortStrike,
            ) {
                Ok(()) => {
                    choice = Some((wing, base, region));
                    break 'search;
                }
                Err(e) => {
                    if errors.len() < 8 {
                        errors.push((wing, base, region, e.to_string()));
                    }
                }
            }
        }
    }
    let (wing, base, region) = choice.unwrap_or_else(|| {
        panic!("actual native wing/port/range/payload/fuel prerequisite missing; attempts={attempts} ports={ports:?} errors={errors:?}")
    });
    // Explicit positive-scenario setup: a genuinely docked target fleet stays
    // in port by the REAL owner-side player command. ManualFocus keeps AI joint
    // tasking from replacing that order. No hull, position, HP or stock is set.
    let target_fleets = target_positions
        .iter()
        .filter(|p| {
            p.physical_port.is_some_and(|port| {
                data.states.iter().position(|s| s.provinces.contains(&port)).is_some_and(|s| w.st.state_air_zone.get(s) == Some(&region))
            })
        })
        .filter_map(|p| p.fleet)
        .filter(|f| holdable.contains(f))
        .collect::<BTreeSet<_>>();
    assert!(!target_fleets.is_empty(), "positive native target needs a real docked holdable fleet");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(target) }),
            Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(target) }),
        ],
    );
    let mut target_runtime = Runtime::from_world(&w);
    for &fleet in &target_fleets {
        execute(
            &mut w,
            &mut target_runtime,
            target,
            &format!("native-covert-target-hold-{fleet}"),
            Action::FleetHold { fleet_id: fleet, stay: true },
        );
    }
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) })],
    );
    rt = Runtime::from_world(&w);
    let held = crate::query::app::naval_ship_positions(&crate::query::RULES, &w, target);
    assert!(
        target_positions
            .iter()
            .filter(|p| p.fleet.is_some_and(|f| target_fleets.contains(&f)))
            .all(|p| held.iter().any(|q| q.ship == p.ship && q.physical_port == p.physical_port)),
        "Hold must preserve every actual already-docked target position"
    );
    let original_base = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state as usize;
    if base != original_base {
        let state = data.states[base].id;
        execute(&mut w, &mut rt, owner, "covert-rebase", Action::AirRebase { wing_id: wing, state });
    }
    execute(
        &mut w,
        &mut rt,
        owner,
        "covert-air-mission",
        Action::AirMission { wing_id: wing, mission: "port_strike".into(), zone: Some(region) },
    );
    assert_eq!(
        w.air.wings.iter().find(|a| a.id == wing).map(|a| (a.base_state as usize, a.mission, a.target_zone)),
        Some((base, AirMission::PortStrike, Some(region)))
    );
    let national_before = crate::query::airport_fuel::panel(&crate::query::RULES, &w, owner).national_available_micro;
    assert!(national_before > 0, "actual national stock required; no fuel top-up");
    let preview = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(owner), op as u16, target, &[0, 1]).unwrap();
    assert!(
        preview.factory_work.iter().any(|&(amount, total, remaining)| amount == 15 && total == 75 && remaining == 75),
        "native mandatory15x5 factory work must remain real: {:?}",
        preview.factory_work
    );
    // The selected native phases can add more work (e.g. diplomatic
    // infiltration also needs1factory x15days). Derive a conservative finite
    // bound from the WHOLE immutable bill, even at one paid factory-day/day.
    // All materials must already exist; no future production or top-up fixture.
    assert!(
        preview
            .equipment
            .iter()
            .all(|(_, required, collected, available, _)| u64::from(*collected) + u64::from(*available) >= u64::from(*required)),
        "native stock must fund the actual selected phase bill: {:?}",
        preview.equipment
    );
    let preparation_bound =
        preview.factory_work.iter().try_fold(2u64, |sum, &(_, total, _)| sum.checked_add(total)).expect("bounded native work sum");
    assert!(preparation_bound <= 128, "native positive fixture exceeds its declared bounded preparation scope: {preparation_bound}");
    let (request, receipt) = execute(
        &mut w,
        &mut rt,
        owner,
        "native-covert-prepare",
        Action::IntelCoordinatedStrikePrepare {
            operation: def.id.clone(),
            target: "ENG".into(),
            operatives: vec![0, 1],
            strategic_region: region,
            wing,
            mission: "port_strike".into(),
        },
    );
    let pending = result(&w, owner);
    assert_eq!(pending["launched"], false);
    assert_eq!(pending["finished"], false);
    assert!(pending["attacks"].as_array().unwrap().is_empty());
    let mut loaded = reload(&w);
    same(&w, &loaded);
    replay(&mut loaded, owner, &request, &receipt);
    same(&w, &loaded);
    // Actual normal daily collection of the unchanged native bill. Never set
    // factory progress, collected cargo, paid or started fields in the fixture.
    for _ in 0..preparation_bound {
        if aoww_core::sim::intel_preparation::intel_operation_is_prepared(&w, CountryId(owner), op as u16, target) {
            break;
        }
        one.install(|| crate::sim::world_day::try_step_day(&mut w)).unwrap();
        eight.install(|| crate::sim::world_day::try_step_day(&mut loaded)).unwrap();
        same(&w, &loaded);
    }
    let paid = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(owner), op as u16, target, &[0, 1]).unwrap();
    assert!(paid.started && !paid.legacy_paid, "actual factories/materials must finish within bounded preparation: {paid:?}");
    assert!(paid.factory_work.iter().any(|&(amount, total, remaining)| amount == 15 && total == 75 && remaining == 0));
    assert!(paid.factory_work.iter().all(|&(_, _, remaining)| remaining == 0), "all selected native phase work must actually be paid");
    assert!(paid.equipment.iter().all(|(_, required, collected, _, _)| required == collected));
    assert_eq!(result(&w, owner)["launched"], false, "must save pending before real completion");
    let running =
        w.people.agency[c].as_ref().unwrap().operations.iter().find(|a| a.def as usize == op && a.target == target).unwrap().clone();
    let completion = crate::testkit::fixture_successful_operation_day(&w, owner, &running, 128)
        .expect("bounded deterministic successful native completion calendar required");
    // Explicit calendar/near-completion fixture only after REAL preparation.
    // Same native definition, risk stream and counter; no outcome injection.
    for world in [&mut w, &mut loaded] {
        world.day = completion;
        world.people.agency[c]
            .as_mut()
            .unwrap()
            .operations
            .iter_mut()
            .find(|a| a.def as usize == op && a.target == target)
            .unwrap()
            .days_left = 1;
    }
    loaded = reload(&loaded);
    same(&w, &loaded);
    one.install(|| crate::sim::world_day::try_step_day(&mut w)).unwrap();
    eight.install(|| crate::sim::world_day::try_step_day(&mut loaded)).unwrap();
    same(&w, &loaded);
    assert!(w.wars.at_war(owner, target), "normal native completion must actually declare war");
    assert_eq!(result(&w, owner)["launched"], true);
    assert_eq!(result(&w, owner)["failure"], "");
    loaded = reload(&loaded);
    same(&w, &loaded); // launched, before first scheduled flight
    for _ in 0..4 {
        one.install(|| crate::sim::world_day::try_step_day(&mut w)).unwrap();
        eight.install(|| crate::sim::world_day::try_step_day(&mut loaded)).unwrap();
        same(&w, &loaded);
        if result(&w, owner)["finished"] == true {
            break;
        }
    }
    let done = result(&w, owner);
    let attacks = done["attacks"].as_array().unwrap();
    assert_eq!(done["failure"], "", "actual covert consumer refusal must remain a failure: {done}");
    assert_eq!(done["finished"], true);
    assert_eq!(done["remaining"], 0);
    assert_eq!(attacks.len(), 12);
    assert!(
        attacks.iter().all(|a| a["fuel_micro"].as_u64().is_some_and(|n| n > 0) && a["sorties"].as_u64().is_some_and(|n| n > 0)),
        "every actual covert flight must spend real fuel and launch sorties: {attacks:?}"
    );
    assert!(
        attacks.iter().any(|a| a["hull_damage"].as_f64().is_some_and(|n| n > 0.0)),
        "at least one true covert consumer must damage a native hull; ordinary daily port damage alone is insufficient"
    );
    assert_eq!(attacks.iter().map(|a| a["hour"].as_u64().unwrap()).collect::<BTreeSet<_>>().len(), 12);
    assert!(
        w.naval.runtime.ships().any(|s| native_ships.contains(&s.id.0) && s.hp < s.hp_max),
        "native live hull projection must also witness physical damage"
    );
    // National daily income/normal sortie use are deliberately not attributed
    // to covert flight. Per-attack fuel_micro is the exact consumer debit.
    eprintln!(
        "native covert national fuel witness before={national_before} after={} selected_wing={wing} actual_region={region} actual_ports={ports:?}",
        crate::query::airport_fuel::panel(&crate::query::RULES, &w, owner).national_available_micro
    );
    let mut resumed = reload(&loaded);
    replay(&mut resumed, owner, &request, &receipt);
    same(&w, &resumed);
    replay(&mut w, owner, &request, &receipt);
    same(&w, &resumed);
    one.install(|| crate::sim::world_day::try_step_day(&mut w)).unwrap();
    eight.install(|| crate::sim::world_day::try_step_day(&mut resumed)).unwrap();
    same(&w, &resumed);
    assert_eq!(result(&w, owner), done, "finished receipt cannot launch/debit another covert window after Header continuation");
    assert!(native_definition == format!("{:?}", w.st.intel_data.operations[op]), "native definition/outcome/cost tree unchanged");
}
