//! Atomicity, ownership and read/command/read tests for army and war-goal JSON.
use super::*;
use crate::sim::CountryId;
use crate::sim::{Division, NO_HOP, NONE, WarMode};

fn fixture() -> (World, u16, u16) {
    let (mut w, data) = crate::testkit::coastal_world(WarMode::None);
    let owner = data.tag("GER").unwrap();
    let enemy = data.tag("POL").unwrap();
    w.session.human_country = Some(owner);
    w.divisions = [(10, owner, 1), (11, owner, 2), (20, enemy, 12)]
        .into_iter()
        .map(|(id, owner, loc)| Division {
            id,
            owner: aoww_types::CountryId(owner),
            loc,
            strength: 1000,
            org: 1000,
            army: NONE,
            order: NO_HOP,
            front: aoww_types::CountryId(NONE),
            ..Default::default()
        })
        .collect();
    (w, owner, enemy)
}

#[test]
fn player_navy_automatic_name_preview_build_checkpoint_and_replay() {
    use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipNameGroup};
    let (mut w, owner, _) = fixture();
    let tag = w.st.tags[owner as usize].clone();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == owner).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "json_hull".into(),
        HullDef {
            name: "json_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("build_cost_ic".into(), 10.0), ("max_strength".into(), 25.0)]),
            ..Default::default()
        },
    );
    catalog.name_groups.insert(
        "JSON_NAMES".into(),
        ShipNameGroup {
            countries: std::collections::BTreeSet::from([tag]),
            ship_types: std::collections::BTreeSet::from(["json_hull".into()]),
            prefix: "MS ".into(),
            fallback: "Boat %d".into(),
            unique: vec!["Alpha".into(), "Beta".into()],
            ..Default::default()
        },
    );
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_catalog = std::sync::Arc::new(catalog);
    st.naval_bases[port as usize] = 1;
    crate::testkit::set_offsite_dockyards(&mut w, owner, 3);
    let before = bytes(&w);
    assert_eq!(
        aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(&w, CountryId(owner), "json_hull", None).unwrap(),
        "MS Alpha"
    );
    assert_eq!(bytes(&w), before);
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"auto-naval-name","player_revision":0,
        "action":{"kind":"navy_build","hull":"json_hull","port":port,"dockyards":1}}))
    .unwrap();
    let mut rt = Runtime::default();
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    assert_eq!(w.naval.work.len(), 1);
    assert_eq!(w.naval.work[0].name, "MS Alpha");
    assert_eq!(
        aoww_core::sim::naval_construction::naming_history::preview_naval_ship_name(&w, CountryId(owner), "json_hull", None).unwrap(),
        "MS Beta"
    );
    let rows = crate::player::navy::query(&w, owner);
    assert!(rows.iter().any(|row| row["kind"] == "design" && row["next_ship_name"] == "MS Beta"));
    let path = crate::testkit::TempSave::new("v140-player-naval-names");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.naval.work.clear();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut restarted = Runtime::from_world(&restored);
    let before = bytes(&restored);
    assert_eq!(restarted.execute(&mut restored, owner, &request).unwrap(), receipt);
    assert_eq!(before, bytes(&restored));
    exec(
        &mut restored,
        &mut restarted,
        owner,
        Action::NavyBuild { hull: "json_hull".into(), variant: None, name: String::new(), port, dockyards: 1 },
    );
    assert_eq!(restored.naval.work[1].name, "MS Beta");
}

fn bytes(w: &World) -> Vec<u8> {
    crate::testkit::world_bytes(w)
}

#[test]
fn player_advance_commits_one_day_and_exact_retry_keeps_the_same_receipt() {
    let (mut w, owner, _) = fixture();
    let mut runtime = Runtime::from_world(&w);
    let request = ActionRequest { command_id: "advance-one-day".into(), player_revision: 0, action: Action::Advance { days: 1 } };
    let receipt = runtime.execute(&mut w, owner, &request).unwrap();
    assert_eq!(receipt["advanced"], 1);
    assert_eq!(receipt["outcome"], "committed");
    assert_eq!((w.day, runtime.revision, w.session.player_command_journal.receipts.len()), (1, 1, 1));
    let before = bytes(&w);
    assert_eq!(runtime.execute(&mut w, owner, &request).unwrap(), receipt);
    assert_eq!(bytes(&w), before);
}

#[test]
fn stopped_advances_distinguish_no_progress_from_partial_and_replay_after_reload() {
    for (stop, outcome) in [(0, "unchanged"), (1, "partial")] {
        let (mut w, owner, _) = fixture();
        let mut runtime = Runtime::from_world(&w);
        let request = ActionRequest { command_id: "stop".into(), player_revision: 0, action: Action::Advance { days: 3 } };
        let receipt = runtime.execute_with_advance_policy(&mut w, owner, &request, &|world, _| world.day >= stop).unwrap();
        assert_eq!(receipt["outcome"], outcome);
        assert_eq!(receipt["stop_reason"], "notification");
        assert_eq!((w.day, runtime.revision, w.session.player_command_journal.receipts.len()), (stop, 1, 1));
        let path = crate::testkit::TempSave::new("stopped-advance");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let (mut w, _, _) = fixture();
        aoww_core::sim::save_state::load_from(&mut w, &path).unwrap();
        let before = bytes(&w);
        let mut restarted = Runtime::from_world(&w);
        assert_eq!(restarted.execute(&mut w, owner, &request).unwrap(), receipt);
        assert_eq!(bytes(&w), before);
    }
}

#[test]
fn player_advance_unresolved_energy_returns_an_error_without_mutation_or_panic() {
    let (mut w, owner, _) = fixture();
    crate::testkit::inject_fixture_unresolved_energy_modifier(&mut w);
    let mut runtime = Runtime::from_world(&w);
    let before = (w.day, aoww_core::sim::world_day::checksum(&w), runtime.revision, w.session.player_command_journal.receipts.len());
    let request =
        ActionRequest { command_id: "unresolved-advance".into(), player_revision: runtime.revision, action: Action::Advance { days: 1 } };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runtime.execute(&mut w, owner, &request)));
    let error = result.expect("Advance must return an error, not kill the simulation thread").unwrap_err();
    assert!(error.contains("fixture_missing_energy_definition"));
    assert_eq!((w.day, aoww_core::sim::world_day::checksum(&w), runtime.revision, w.session.player_command_journal.receipts.len()), before);
    assert_eq!(runtime.execute(&mut w, owner, &request).unwrap_err(), error, "exact retry remains refused");
}

#[test]
fn player_advance_midday_energy_script_error_preserves_world_and_receipts_then_retries() {
    for delay in [0, 2] {
        check_late_failure(delay);
    }
}

fn check_late_failure(delay: u32) {
    let (mut w, owner, _) = fixture();
    let state = (0..crate::testkit::state_count(&w)).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == owner).unwrap();
    crate::testkit::set_state_factories(&mut w, state, 1, 0, 0);
    let modifier = "round3_late_energy";
    let script = |text: &str| crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
    let effect = script(&format!("{} = {{ add_dynamic_modifier = {modifier} }}", crate::testkit::state_id(&w, state)));
    let data = std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).decision_data);
    let category = data.categories.len() as u16;
    data.categories.push(crate::decisions::Category { id: "round3_energy_category".into(), ..Default::default() });
    data.decisions.push(crate::decisions::Decision {
        id: "round3_energy_expiry".into(),
        category,
        remove_effect: Some(effect),
        ..Default::default()
    });
    let decision = w.st.decision_data.decisions.len() as u16 - 1;
    w.statecraft.decisions.decisions_active[owner as usize].push((decision, w.day + delay));
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert(modifier.into(), script("enable = { always = yes } local_factory_energy_consumption = unresolved_energy"));
    assert!(
        aoww_core::sim::energy::energy_report_checked(&w, owner as usize).is_ok(),
        "the modifier is introduced later by actual decision expiry"
    );
    let before = bytes(&w);
    let mut runtime = Runtime::from_world(&w);
    let request = ActionRequest {
        command_id: "late-energy-advance".into(),
        player_revision: runtime.revision,
        action: Action::Advance { days: delay + 1 },
    };
    for _ in 0..2 {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runtime.execute(&mut w, owner, &request)));
        let error = result.expect("a mid-day script error must return through Advance").unwrap_err();
        assert!(error.contains(modifier), "{error}");
        assert_eq!(bytes(&w), before);
        assert_eq!(runtime.revision, request.player_revision);
    }
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert(modifier.into(), script("enable = { always = yes } local_factory_energy_consumption = -0.5"));
    assert!(runtime.execute(&mut w, owner, &request).is_err(), "the original command ID replays its cached refusal");
    let request = ActionRequest { command_id: "late-energy-retry".into(), ..request };
    let receipt = runtime.execute(&mut w, owner, &request).unwrap();
    assert_eq!(receipt["advanced"], delay + 1);
    assert_eq!((w.day, runtime.revision), (delay + 1, request.player_revision + 1));
    assert!(w.statecraft.decisions.decisions_active[owner as usize].is_empty());
    assert!(aoww_core::sim::energy::energy_report_checked(&w, owner as usize).is_ok());
    let committed = bytes(&w);
    assert_eq!(runtime.execute(&mut w, owner, &request).unwrap(), receipt);
    assert_eq!(bytes(&w), committed);
}

#[test]
fn player_army_ability_json_scope_payment_query_and_saved_replay() {
    let (mut w, army, _, _) = crate::testkit::army_ability_world();
    w.session.human_country = Some(0);
    let mut rt = Runtime::default();
    let cp = w.experience.command_power[0];
    let before = bytes(&w);
    let menu = rows(&w, 0, "army_abilities");
    assert!(menu["items"].as_array().unwrap().iter().any(|r| r["id"] == "glider_planes" && r["cost_cp"] == 30));
    assert_eq!(bytes(&w), before);
    reject(&mut w, &mut rt, 0, Action::ArmyAbilityActivate { scope: "group".into(), id: u32::MAX, ability: "glider_planes".into() });
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"actual-glider-activation","player_revision":0,
        "action":{"kind":"army_ability_activate","scope":"army","id":army.id(),"ability":"glider_planes"}}))
    .unwrap();
    let receipt = rt.execute(&mut w, 0, &request).unwrap();
    assert_eq!(w.experience.command_power[0], cp - 30);
    let menu = rows(&w, 0, "army_abilities");
    assert!(
        menu["items"].as_array().unwrap().iter().any(|r| r["scope"] == "army"
            && r["id"] == "glider_planes"
            && r["active_hours_left"] == 168
            && r["strength_per_mille"] == 1000)
    );
    let bytes = bytes(&w);
    let path = crate::testkit::TempSave::new("v160-player-ability");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut restarted = Runtime::from_world(&restored);
    assert_eq!(restarted.execute(&mut restored, 0, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&restored), bytes);
    reject(
        &mut restored,
        &mut restarted,
        0,
        Action::ArmyAbilityActivate { scope: "army".into(), id: army.id(), ability: "glider_planes".into() },
    );
}

#[test]
fn player_fleet_repair_policy_json_permissions_query_save_and_replay() {
    use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
    use crate::naval_ship_runtime::ShipDraft;
    let (mut w, owner, enemy) = fixture();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == owner).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "json_repair".into(),
        HullDef {
            name: "json_repair".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("build_cost_ic".into(), 10.0), ("max_strength".into(), 100.0), ("naval_speed".into(), 10.0)]),
            ..Default::default()
        },
    );
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.naval_catalog = std::sync::Arc::new(catalog);
    // The synthetic coast has eligible provinces but no historical naval bases.
    st.naval_bases[port as usize] = 1;
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(owner), port), 1);
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "json_repair".into(),
            variant: None,
            name: "JSON repair ship".into(),
            fleet: None,
            home_port: Some(port),
            hp: 40.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[owner as usize] += 1;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[id.0]).unwrap();
    let before = bytes(&w);
    let foreign=serde_json::from_value::<ActionRequest>(json!({"command_id":"repair-foreign","player_revision":0,"action":{"kind":"fleet_repair_policy","fleet_id":fleet,"priority":2,"split":true}})).unwrap();
    let mut rt = Runtime::default();
    assert!(rt.execute(&mut w, enemy, &foreign).is_err());
    assert_eq!(before, bytes(&w));
    reject(&mut w, &mut rt, owner, Action::FleetRepairPolicy { fleet_id: fleet, priority: 4, split: true });
    let request=serde_json::from_value::<ActionRequest>(json!({"command_id":"repair-policy","player_revision":0,"action":{"kind":"fleet_repair_policy","fleet_id":fleet,"priority":2,"split":true}})).unwrap();
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    let before = bytes(&w);
    let rows = crate::player::navy::query(&w, owner);
    assert!(rows.iter().any(|r| r["kind"] == "fleet_repair_policy" && r["fleet_id"] == fleet && r["priority"] == 2 && r["split"] == true));
    assert_eq!(before, bytes(&w));
    let path = crate::testkit::TempSave::new("v140-player-repair-policy");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.fleet_repair_policies.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let mut restarted = Runtime::from_world(&loaded);
    let before = bytes(&loaded);
    assert_eq!(restarted.execute(&mut loaded, owner, &request).unwrap(), receipt);
    assert_eq!(before, bytes(&loaded));
}

fn exec(w: &mut World, rt: &mut Runtime, owner: u16, action: Action) -> Value {
    let request = ActionRequest { command_id: format!("cmd-{}-{}", rt.revision, rt.cache.len()), player_revision: rt.revision, action };
    rt.execute(w, owner, &request).unwrap()
}

fn reject(w: &mut World, rt: &mut Runtime, owner: u16, action: Action) {
    let before = bytes(w);
    let revision = rt.revision;
    let request = ActionRequest { command_id: format!("cmd-{}-{}", rt.revision, rt.cache.len()), player_revision: revision, action };
    assert!(rt.execute(w, owner, &request).is_err());
    assert_eq!(bytes(w), before, "rejected action changed saved state");
    assert_eq!(rt.revision, revision);
}

fn rows(w: &World, owner: u16, topic: &str) -> Value {
    query(w, owner, 0, &Query { topic: topic.into(), ..Default::default() }, None).unwrap()
}

#[test]
fn ship_raid_json_uses_real_ship_identity_and_rejects_unknown_hulls_without_mutation() {
    let (mut w, unit, target, ship) = crate::testkit::carrier_raid_world();
    w.session.human_country = Some(0);
    let before = bytes(&w);
    let candidates = query(
        &w,
        0,
        0,
        &Query { topic: "raid_candidates".into(), raid_type: Some("carrier_raid".into()), target: Some(target), ..Default::default() },
        None,
    )
    .unwrap();
    assert!(
        candidates["items"].as_array().unwrap().iter().any(|r| r["source_ship"] == ship && r["unit"] == unit.id && r["blocked"].is_null())
    );
    assert_eq!(bytes(&w), before);
    let mut runtime = Runtime::default();
    reject(
        &mut w,
        &mut runtime,
        0,
        Action::RaidCreateShip {
            raid_type: "carrier_raid".into(),
            target,
            ship: u64::MAX,
            unit_kind: "wing".into(),
            unit: unit.id,
            risk: 0,
        },
    );
    let request:ActionRequest=serde_json::from_value(json!({"command_id":"raid-real-carrier","player_revision":0,"action":{"kind":"raid_create_ship","raid_type":"carrier_raid","target":target,"ship":ship,"unit_kind":"wing","unit":unit.id,"risk":0}})).unwrap();
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    let after = bytes(&w);
    assert_eq!(runtime.execute(&mut w, 0, &request).unwrap(), receipt);
    assert_eq!(bytes(&w), after);
    let active = rows(&w, 0, "raids")["items"].as_array().unwrap().iter().find(|r| r["kind"] == "active").unwrap().clone();
    assert_eq!(active["source_ship"], ship);
    assert_eq!(active["returning"], false);
    let id = u32::try_from(active["id"].as_u64().unwrap()).unwrap();
    reject(&mut w, &mut runtime, 0, Action::RaidLaunch { id });
}

#[test]
fn captured_general_rescue_json_requires_identity_and_epoch_and_replays_without_recreating() {
    let (mut w, unit, source, target, a, b) = crate::testkit::captured_army_leader_test_world();
    w.session.human_country = Some(0);
    let before = bytes(&w);
    let targets =
        query(&w, 0, 0, &Query { topic: "raid_leader_targets".into(), raid_type: Some("rescue".into()), ..Default::default() }, None)
            .unwrap();
    assert_eq!(targets["items"].as_array().unwrap().len(), 2);
    assert_eq!(targets["items"][1]["character"], 1);
    assert_eq!(targets["items"][1]["capture_id"], b);
    let foreign =
        query(&w, 1, 0, &Query { topic: "raid_leader_targets".into(), raid_type: Some("rescue".into()), ..Default::default() }, None)
            .unwrap();
    assert!(foreign["items"].as_array().unwrap().is_empty());
    let candidates = query(
        &w,
        0,
        0,
        &Query {
            topic: "raid_candidates".into(),
            raid_type: Some("rescue".into()),
            target_leader: Some(1),
            target_capture: Some(b),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(
        candidates["items"].as_array().unwrap().iter().any(|r| r["unit"] == unit.id && r["source"] == source && r["blocked"].is_null())
    );
    assert!(
        query(
            &w,
            0,
            0,
            &Query { topic: "raid_candidates".into(), raid_type: Some("rescue".into()), target_leader: Some(1), ..Default::default() },
            None
        )
        .is_err()
    );
    assert_eq!(bytes(&w), before);
    let mut runtime = Runtime::default();
    reject(
        &mut w,
        &mut runtime,
        0,
        Action::RaidCreate { raid_type: "rescue".into(), target, source, unit_kind: "division".into(), unit: unit.id, risk: 0 },
    );
    reject(
        &mut w,
        &mut runtime,
        0,
        Action::RaidCreateCapturedLeader {
            raid_type: "rescue".into(),
            leader: 1,
            capture_id: a,
            source,
            unit_kind: "division".into(),
            unit: unit.id,
            risk: 0,
        },
    );
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"rescue-specific-capture","player_revision":0,
        "action":{"kind":"raid_create_captured_leader","raid_type":"rescue","leader":1,"capture_id":b,"source":source,"unit_kind":"division","unit":unit.id,"risk":0}})).unwrap();
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    let before = bytes(&w);
    assert_eq!(runtime.execute(&mut w, 0, &request).unwrap(), receipt);
    assert_eq!(bytes(&w), before);
    let raid = rows(&w, 0, "raids")["items"].as_array().unwrap().iter().find(|r| r["kind"] == "active").unwrap().clone();
    assert_eq!(raid["target_leader"], 1);
    assert_eq!(raid["target_capture"], b);
    let id = raid["id"].as_u64().unwrap() as u32;
    reject(&mut w, &mut runtime, 0, Action::RaidLaunch { id });
    exec(&mut w, &mut runtime, 0, Action::RaidCancel { id });
    assert!(crate::query::raids::panel(&crate::query::RULES, &w, 0).active.is_empty());
    assert_eq!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 0).unwrap().id, a);
    assert_eq!(aoww_core::sim::captured_army_leaders::captured_army_leader(&w, 1).unwrap().id, b);
}

#[test]
fn peace_json_uses_public_state_ids_and_rejects_unknown_recipient_atomically() {
    let (mut w, owner, enemy) = fixture();
    let state = 0;
    let state_id = crate::query::client::state_inspection(&w, state).unwrap().id;
    w.war.peace_pending.push(crate::sim::PeacePending {
        defeated: enemy,
        winner: owner,
        deadline: w.day + 30,
        states: vec![state as u32],
        participants: vec![crate::sim::PeaceParticipant {
            country: owner,
            contribution: 10.,
            allocation: 10000.,
            granted: 10000.,
            ..Default::default()
        }],
        ..Default::default()
    });
    let result = rows(&w, owner, "peace");
    assert_eq!(result["items"][0]["states"][0]["state"], state_id);
    let mut rt = Runtime::default();
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::PeaceDemand { defeated: "POL".into(), state: state_id, recipient: "NOT_A_TAG".into(), action: "take".into() },
    );
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::PeaceDemand { defeated: "POL".into(), state: u32::MAX, recipient: "GER".into(), action: "take".into() },
    );
}

#[test]
fn army_query_create_assign_rename_exercise_remove_delete_loop() {
    let (mut w, owner, _) = fixture();
    let mut rt = Runtime::default();
    assert_eq!(rows(&w, owner, "divisions")["total"], 2);
    let id = w.army_command.next_army_id;
    exec(&mut w, &mut rt, owner, Action::ArmyCreate { name: " First Army ".into(), divisions: vec![10] });
    assert_eq!(rows(&w, owner, "armies")["items"][0]["name"], "First Army");
    exec(&mut w, &mut rt, owner, Action::ArmyAssign { army_id: id, divisions: vec![11] });
    exec(&mut w, &mut rt, owner, Action::ArmyRename { army_id: id, name: "北方軍".into() });
    exec(&mut w, &mut rt, owner, Action::ArmyExercise { army_id: id, exercising: true });
    assert!(w.army_command.armies[0].exercising);
    assert_eq!(w.army_command.armies[0].divisions, vec![10, 11]);
    exec(&mut w, &mut rt, owner, Action::ArmyUnassign { divisions: vec![10] });
    assert_eq!(w.divisions[0].army, NONE);
    exec(&mut w, &mut rt, owner, Action::ArmyDelete { army_id: id });
    assert_eq!(rows(&w, owner, "armies")["total"], 0);
    assert_eq!(w.divisions[1].army, NONE);
}

#[test]
fn mixed_missing_foreign_dead_and_duplicate_selections_reject_before_creation() {
    let (mut w, owner, _) = fixture();
    let mut rt = Runtime::default();
    for ids in [vec![], vec![10, 20], vec![10, 999], vec![10, 10], vec![10; 1001]] {
        reject(&mut w, &mut rt, owner, Action::ArmyCreate { name: "Army".into(), divisions: ids });
    }
    w.divisions[1].strength = 0;
    reject(&mut w, &mut rt, owner, Action::ArmyCreate { name: "Army".into(), divisions: vec![10, 11] });
    for name in ["".into(), "a".repeat(129), "bad\nname".into()] {
        reject(&mut w, &mut rt, owner, Action::ArmyCreate { name, divisions: vec![10] });
    }
    w.army_command.next_army_id = NONE as u32;
    reject(&mut w, &mut rt, owner, Action::ArmyCreate { name: "Army".into(), divisions: vec![10] });
}

#[test]
fn move_front_release_validate_destination_and_preserve_existing_orders_on_rejection() {
    let (mut w, owner, enemy) = fixture();
    let mut rt = Runtime::default();
    exec(&mut w, &mut rt, owner, Action::DivisionsMove { divisions: vec![10, 11], target: 3 });
    assert!(w.divisions[..2].iter().all(|d| d.manual && d.order == 3));
    for target in [0, u32::MAX, 12] {
        reject(&mut w, &mut rt, owner, Action::DivisionsMove { divisions: vec![10, 11], target });
    }
    reject(&mut w, &mut rt, owner, Action::DivisionsRelease { divisions: vec![10, 20] });
    reject(&mut w, &mut rt, owner, Action::DivisionsFront { divisions: vec![10], enemy: "POL".into() });
    w.wars.declare(owner, enemy);
    exec(&mut w, &mut rt, owner, Action::DivisionsFront { divisions: vec![10, 11], enemy: "pol".into() });
    assert_eq!(w.divisions[0].front, enemy);
    exec(&mut w, &mut rt, owner, Action::DivisionsRelease { divisions: vec![10, 11] });
    assert!(!w.divisions[0].manual);
}

#[test]
fn army_ownership_and_commander_capacity_are_atomic() {
    let (mut w, owner, enemy) = fixture();
    std::sync::Arc::make_mut(&mut w.people.character_data).characters.push(crate::characters::Character {
        id: "general".into(),
        name: "General".into(),
        leader: Some(crate::characters::Leader::default()),
        ..Default::default()
    });
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    std::sync::Arc::make_mut(&mut st.defines).corps_commander_divisions_cap = 1;
    w.people.characters[owner as usize].insert("general".into());
    let mut rt = Runtime::default();
    let id = w.army_command.next_army_id;
    exec(&mut w, &mut rt, owner, Action::ArmyCreate { name: "Army".into(), divisions: vec![10] });
    exec(&mut w, &mut rt, owner, Action::ArmyGeneral { army_id: id, general: Some(0) });
    reject(&mut w, &mut rt, owner, Action::ArmyAssign { army_id: id, divisions: vec![11] });
    reject(&mut w, &mut rt, owner, Action::ArmyGeneral { army_id: id, general: Some(999) });
    w.army_command.armies[0].owner = enemy;
    reject(&mut w, &mut rt, owner, Action::ArmyDelete { army_id: id });
    reject(&mut w, &mut rt, owner, Action::ArmyRename { army_id: id, name: "stolen".into() });
    assert_eq!(rows(&w, owner, "armies")["total"], 0);
}

#[test]
fn army_retry_and_stale_revision_never_create_twice() {
    let (mut w, owner, _) = fixture();
    let mut rt = Runtime::default();
    let request = ActionRequest {
        command_id: "create".into(),
        player_revision: 0,
        action: Action::ArmyCreate { name: "Army".into(), divisions: vec![10] },
    };
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    let state = bytes(&w);
    assert_eq!(rt.execute(&mut w, owner, &request).unwrap(), receipt);
    assert!(rt.execute(&mut w, owner, &ActionRequest { command_id: "stale".into(), ..request.clone() }).is_err());
    assert!(rt.execute(&mut w, owner, &ActionRequest { action: Action::ArmyDelete { army_id: 0 }, ..request }).is_err());
    assert_eq!(bytes(&w), state);
    assert_eq!(rt.revision, 1);
}

#[test]
fn player_checkpoint_restart_returns_receipt_without_creating_twice() {
    let (mut w, owner, _) = fixture();
    let request = ActionRequest {
        command_id: "persistent-army".into(),
        player_revision: 0,
        action: Action::ArmyCreate { name: "Saved army".into(), divisions: vec![10] },
    };
    let receipt = Runtime::default().execute(&mut w, owner, &request).unwrap();
    let path = crate::testkit::TempSave::new("journal-restart");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut restored, _, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut runtime = Runtime::from_world(&restored);
    assert_eq!(runtime.revision, 1);
    let before = bytes(&restored);
    assert_eq!(runtime.execute(&mut restored, owner, &request).unwrap(), receipt);
    assert_eq!(bytes(&restored), before);
    assert_eq!(rows(&restored, owner, "armies")["total"], 1);
    assert_eq!(runtime.revision, 1);
    let mut changed = request.clone();
    changed.action = Action::ArmyCreate { name: "Changed arguments".into(), divisions: vec![11] };
    assert!(runtime.execute(&mut restored, owner, &changed).unwrap_err().contains("different arguments"));
    assert_eq!(bytes(&restored), before);
    let army_id = restored.army_command.armies[0].id;
    let next = runtime
        .execute(
            &mut restored,
            owner,
            &ActionRequest {
                command_id: "next".into(),
                player_revision: 1,
                action: Action::ArmyRename { army_id, name: "After restart".into() },
            },
        )
        .unwrap();
    assert_eq!(next["player_revision"], 2);
    assert_eq!(restored.session.player_command_journal.receipts.len(), 2);
}

#[test]
fn player_loading_old_branch_replaces_the_command_namespace() {
    let (mut w, owner, _) = fixture();
    let mut saved = w.clone();
    let mut runtime = Runtime::default();
    let request = ActionRequest {
        command_id: "branch-command".into(),
        player_revision: 0,
        action: Action::ArmyCreate { name: "Old branch".into(), divisions: vec![10] },
    };
    runtime.execute(&mut w, owner, &request).unwrap();
    runtime.loaded(&mut saved);
    assert!(runtime.cache.is_empty());
    assert_eq!(runtime.revision, 2);
    assert!(saved.army_command.armies.is_empty());
    let replay = ActionRequest { player_revision: 2, ..request };
    let value = runtime.execute(&mut saved, owner, &replay).unwrap();
    assert_eq!(value["player_revision"], 3);
    assert_eq!(saved.army_command.armies.len(), 1);
    assert_eq!(saved.session.player_command_journal.receipts.len(), 1);
}

#[test]
fn player_failed_request_does_not_change_saved_journal_or_revision() {
    let (mut w, owner, _) = fixture();
    let mut runtime = Runtime::default();
    let request = ActionRequest {
        command_id: "refused".into(),
        player_revision: 0,
        action: Action::ArmyCreate { name: "Invalid".into(), divisions: vec![20] },
    };
    let before = bytes(&w);
    let error = runtime.execute(&mut w, owner, &request).unwrap_err();
    assert_eq!(bytes(&w), before);
    assert!(w.session.player_command_journal.receipts.is_empty());
    assert_eq!(runtime.execute(&mut w, owner, &request).unwrap_err(), error);
    assert_eq!(bytes(&w), before);
}

#[test]
fn player_army_groups_transfer_query_unassign_and_reject_atomically() {
    let (mut w, owner, enemy) = fixture();
    let mut runtime = Runtime::default();
    exec(&mut w, &mut runtime, owner, Action::ArmyCreate { name: "Army A".into(), divisions: vec![10] });
    let army = w.army_command.armies[0].id;
    exec(&mut w, &mut runtime, owner, Action::ArmyGroupCreate { name: "Group A".into() });
    let first = w.army_command.army_groups[0].id;
    exec(&mut w, &mut runtime, owner, Action::ArmyGroupAssign { group_id: first, armies: vec![army] });
    exec(&mut w, &mut runtime, owner, Action::ArmyGroupCreate { name: "Group B".into() });
    let second = w.army_command.army_groups[1].id;
    exec(&mut w, &mut runtime, owner, Action::ArmyGroupAssign { group_id: second, armies: vec![army] });
    assert!(w.army_command.army_groups[0].armies.is_empty());
    assert_eq!(w.army_command.army_groups[1].armies, vec![army]);
    assert_eq!(rows(&w, owner, "army_groups")["total"], 2);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(enemy), name: "Foreign".into() })],
    );
    let foreign = w.army_command.armies.iter().find(|a| a.owner == enemy).unwrap().id;
    reject(&mut w, &mut runtime, owner, Action::ArmyGroupAssign { group_id: first, armies: vec![army, foreign] });
    reject(&mut w, &mut runtime, owner, Action::ArmyGroupAssign { group_id: first, armies: vec![army, army] });
    reject(&mut w, &mut runtime, owner, Action::ArmyGroupMarshal { group_id: first, marshal: Some(u32::MAX) });
    reject(&mut w, &mut runtime, owner, Action::ArmyGroupRename { group_id: first, name: "\n".into() });
    exec(&mut w, &mut runtime, owner, Action::ArmyGroupUnassign { army_id: army });
    assert!(w.army_command.army_groups.iter().all(|g| g.armies.is_empty()));
    exec(&mut w, &mut runtime, owner, Action::ArmyGroupRename { group_id: first, name: "Renamed".into() });
    exec(&mut w, &mut runtime, owner, Action::ArmyGroupDelete { group_id: second });
    assert_eq!(rows(&w, owner, "army_groups")["items"][0]["name"], "Renamed");
}

#[test]
fn player_drawn_plans_execute_stop_delete_and_bad_selection_are_atomic() {
    let (mut w, owner, _) = fixture();
    let mut runtime = Runtime::default();
    exec(
        &mut w,
        &mut runtime,
        owner,
        Action::BattlePlanCreate { line_kind: "front".into(), points: vec![1, 2], divisions: vec![10, 11], parent: None },
    );
    let root = w.army_command.battle_plans[0].id;
    exec(
        &mut w,
        &mut runtime,
        owner,
        Action::BattlePlanCreate { line_kind: "offensive".into(), points: vec![12], divisions: vec![], parent: Some(root) },
    );
    assert_eq!(rows(&w, owner, "battle_plans")["total"], 2);
    reject(
        &mut w,
        &mut runtime,
        owner,
        Action::BattlePlanCreate { line_kind: "fallback".into(), points: vec![12, 13], divisions: vec![10], parent: None },
    );
    reject(
        &mut w,
        &mut runtime,
        owner,
        Action::BattlePlanCreate { line_kind: "front".into(), points: vec![1, 2], divisions: vec![10, 20], parent: None },
    );
    reject(
        &mut w,
        &mut runtime,
        owner,
        Action::BattlePlanCreate { line_kind: "offensive".into(), points: vec![12], divisions: vec![], parent: Some(u32::MAX) },
    );
    reject(
        &mut w,
        &mut runtime,
        owner,
        Action::BattlePlanCreate { line_kind: "front".into(), points: vec![u32::MAX], divisions: vec![10], parent: None },
    );
    exec(&mut w, &mut runtime, owner, Action::BattlePlansExecute { execute: true });
    assert!(w.army_command.battle_plans.iter().all(|p| p.active));
    exec(&mut w, &mut runtime, owner, Action::BattlePlansExecute { execute: false });
    assert!(w.army_command.battle_plans.iter().all(|p| !p.active));
    exec(&mut w, &mut runtime, owner, Action::BattlePlanDelete { plan_id: root });
    assert!(w.army_command.battle_plans.is_empty(), "deleting the root removes its offensive descendants");
}

#[test]
fn at_sea_selection_and_disconnected_move_reject_as_a_whole() {
    let (mut w, owner, enemy) = fixture();
    let mut rt = Runtime::default();
    w.divisions[1].loc = 61;
    w.pools.convoys[owner as usize] = 100;
    // The save writer reconstructs a real coast-to-coast sea route for this voyage.
    w.logistics.transit.sailings.push(crate::sim::Sailing { division: 11, owner, target: 62, arrive_day: 10, convoys: 1 });
    for action in [
        Action::ArmyCreate { name: "Army".into(), divisions: vec![10, 11] },
        Action::DivisionsMove { divisions: vec![10, 11], target: 3 },
        Action::DivisionsRelease { divisions: vec![10, 11] },
    ] {
        reject(&mut w, &mut rt, owner, action);
    }
    assert_eq!(
        query(&w, owner, 0, &Query { topic: "divisions".into(), available_only: true, ..Default::default() }, None).unwrap()["total"],
        1
    );
    w.logistics.transit.sailings.clear();
    // An owned enclave is a legal target province but cannot be reached through neutral land.
    w.controller.fill(aoww_types::CountryId(enemy));
    w.controller[1] = aoww_types::CountryId(owner);
    w.controller[2] = aoww_types::CountryId(owner);
    w.controller[72] = aoww_types::CountryId(owner);
    reject(&mut w, &mut rt, owner, Action::DivisionsMove { divisions: vec![10, 11], target: 72 });
}

#[test]
fn diplomacy_uses_backend_cost_eligibility_cancellation_and_declaration() {
    let (mut w, owner, enemy) = fixture();
    let mut rt = Runtime::default();
    w.politics.political_power[owner as usize] = 0;
    reject(&mut w, &mut rt, owner, Action::DiplomacyJustify { target: "POL".into() });
    w.politics.political_power[owner as usize] = 10000;
    assert_eq!(rows(&w, owner, "diplomacy")["items"][0]["can_justify"], true);
    let mut direct = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut direct,
        &[Command::Diplomacy(crate::sim::DiplomacyCommand::Justify { owner: CountryId(owner), target: enemy })],
    );
    exec(&mut w, &mut rt, owner, Action::DiplomacyJustify { target: "POL".into() });
    // The JSON path also records its receipt (v137); the world is otherwise the same.
    direct.session.player_command_journal = w.session.player_command_journal.clone();
    assert_eq!(bytes(&w), bytes(&direct));
    reject(&mut w, &mut rt, owner, Action::DiplomacyJustify { target: "POL".into() });
    exec(&mut w, &mut rt, owner, Action::DiplomacyCancelJustification);
    reject(&mut w, &mut rt, owner, Action::DiplomacyCancelJustification);
    reject(&mut w, &mut rt, owner, Action::DiplomacyDeclareWar { target: "POL".into() });
    w.statecraft.war_goals.wargoals[owner as usize].push(enemy);
    let truce_end = w.day + 10;
    crate::sim::peace::lifecycle::add_truce(&mut w, owner, enemy, truce_end);
    reject(&mut w, &mut rt, owner, Action::DiplomacyDeclareWar { target: "POL".into() });
    w.diplomacy.truces.clear();
    exec(&mut w, &mut rt, owner, Action::DiplomacyDeclareWar { target: "POL".into() });
    assert!(w.wars.at_war(owner, enemy));
    assert!(!w.statecraft.war_goals.wargoals[owner as usize].contains(&enemy));
}

#[test]
fn queries_are_read_only_paginated_and_never_expose_foreign_armies_or_goals() {
    let (w, owner, _) = fixture();
    let before = bytes(&w);
    for topic in ["divisions", "armies", "commanders", "owned_provinces", "diplomacy"] {
        let result = query(&w, owner, 7, &Query { topic: topic.into(), limit: Some(1), ..Default::default() }, None).unwrap();
        assert!(result["items"].as_array().unwrap().len() <= 1);
        assert_eq!(result["player_revision"], 7);
        let text = result.to_string();
        for key in ["checksum", "enemy_divisions", "enemy_wargoals", "flags", "script"] {
            assert!(!text.contains(key));
        }
    }
    assert_eq!(bytes(&w), before);
    let filtered = query(&w, owner, 0, &Query { topic: "divisions".into(), search: "20".into(), ..Default::default() }, None).unwrap();
    assert_eq!(filtered["total"], 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn real_roster_army_and_diplomacy_queries_and_creation_use_installed_data() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let owner = data.tag("GER").unwrap();
    w.session.human_country = Some(owner);
    let mut rt = Runtime::default();
    let div = rows(&w, owner, "divisions")["items"][0]["id"].as_u64().unwrap() as u32;
    let general = rows(&w, owner, "commanders")["items"][0]["id"].as_u64().unwrap() as u32;
    let id = w.army_command.next_army_id;
    exec(&mut w, &mut rt, owner, Action::ArmyCreate { name: "JSON acceptance".into(), divisions: vec![div] });
    exec(&mut w, &mut rt, owner, Action::ArmyGeneral { army_id: id, general: Some(general) });
    assert_eq!(w.army_command.armies.iter().find(|a| a.id == id).unwrap().general, Some(general));
    assert!(rows(&w, owner, "diplomacy")["total"].as_u64().unwrap() > 1);
}

#[test]
fn player_operations_construction_public_ids_queue_and_atomic_rejection() {
    let (mut w, owner, enemy) = fixture();
    let before = bytes(&w);
    let view = rows(&w, owner, "construction");
    assert_eq!(bytes(&w), before);
    let (state, building) = view["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["kind"] == "state")
        .find_map(|s| {
            s["buildings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|b| b["available_levels"].as_i64().unwrap() > 1)
                .map(|b| (s["state"].as_u64().unwrap() as u32, b["building"].as_str().unwrap().to_owned()))
        })
        .unwrap();
    let mut rt = Runtime::default();
    exec(&mut w, &mut rt, owner, Action::ConstructionBuild { state, province: None, building: building.clone(), count: 2 });
    assert_eq!(w.production.build_queue[owner as usize].len(), 2);
    exec(&mut w, &mut rt, owner, Action::ConstructionMove { index: 1, up: true });
    reject(&mut w, &mut rt, owner, Action::ConstructionMove { index: 0, up: true });
    reject(&mut w, &mut rt, owner, Action::ConstructionBuild { state, province: None, building: building.clone(), count: u16::MAX });
    let foreign =
        (0..crate::query::client::state_count(&w)).find(|i| aoww_core::sim::world_map_state::state_holder(&w, *i) == enemy).unwrap();
    let foreign_id = crate::query::client::state_inspection(&w, foreign).unwrap().id;
    reject(&mut w, &mut rt, owner, Action::ConstructionBuild { state: foreign_id, province: None, building, count: 1 });
    reject(&mut w, &mut rt, owner, Action::ConstructionRailway { start: 1, target: u32::MAX, levels: 1 });
    exec(&mut w, &mut rt, owner, Action::ConstructionCancel { index: 1 });
    exec(&mut w, &mut rt, owner, Action::ConstructionCancel { index: 0 });
    assert!(w.production.build_queue[owner as usize].is_empty());
}

#[test]
fn player_operations_air_reserves_mission_rebase_and_return() {
    let (mut w, owner, enemy) = fixture();
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters[owner as usize] = 50;
    let bases = crate::query::client::player_air_bases(&crate::query::RULES, &w, owner);
    let state = bases[0].0;
    let mut rt = Runtime::default();
    let wing_id = w.air.air_service.next_wing_id;
    exec(&mut w, &mut rt, owner, Action::AirDeploy { state, wing_type: "fighter".into(), count: 30 });
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[owner as usize].fighters, 20);
    reject(&mut w, &mut rt, owner, Action::AirDeploy { state, wing_type: "fighter".into(), count: 21 });
    reject(&mut w, &mut rt, owner, Action::AirMission { wing_id, mission: "close_air_support".into(), zone: None });
    reject(&mut w, &mut rt, owner, Action::AirMission { wing_id, mission: "air_superiority".into(), zone: Some(u16::MAX) });
    let foreign = crate::query::client::player_air_bases(&crate::query::RULES, &w, enemy)[0].0;
    reject(&mut w, &mut rt, owner, Action::AirRebase { wing_id, state: foreign });
    exec(&mut w, &mut rt, owner, Action::AirMission { wing_id, mission: "none".into(), zone: None });
    exec(&mut w, &mut rt, owner, Action::AirModels { wing_id, batches: vec![AircraftBatch { model: None, count: 30 }] });
    exec(&mut w, &mut rt, owner, Action::AirDisband { wing_id });
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[owner as usize].fighters, 50);
    assert_eq!(rows(&w, owner, "air")["items"].as_array().unwrap().iter().filter(|r| r["kind"] == "wing").count(), 0);
}

#[test]
fn player_carrier_embark_json_rejects_missing_hull_and_foreign_wing_without_mutation() {
    let (mut w, owner, enemy) = fixture();
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters[owner as usize] = 10;
    let state = crate::query::client::player_air_bases(&crate::query::RULES, &w, owner)[0].0;
    let mut rt = Runtime::default();
    let wing_id = w.air.air_service.next_wing_id;
    exec(&mut w, &mut rt, owner, Action::AirDeploy { state, wing_type: "fighter".into(), count: 10 });
    let before = bytes(&w);
    let view = rows(&w, owner, "air");
    let wing = view["items"].as_array().unwrap().iter().find(|row| row["kind"] == "wing" && row["id"] == wing_id).unwrap();
    assert!(wing["carrier"].is_null());
    assert!(wing["carrier_choices"].as_array().unwrap().is_empty());
    assert_eq!(bytes(&w), before, "carrier previews must leave the world unchanged");
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"missing-carrier","player_revision":rt.revision,
        "action":{"kind":"air_embark","wing_id":wing_id,"ship":u64::MAX}}))
    .unwrap();
    let revision = rt.revision;
    assert!(rt.execute(&mut w, owner, &request).unwrap_err().contains("carrier"));
    assert_eq!(bytes(&w), before);
    assert_eq!(rt.revision, revision);
    reject(&mut w, &mut rt, enemy, Action::AirEmbark { wing_id, ship: u64::MAX });
    assert_eq!(bytes(&w), before);
}

#[test]
fn player_operations_trade_refusal_cancel_and_request_response() {
    let (mut w, owner, enemy) = fixture();
    let mut rt = Runtime::default();
    w.politics.ideology[enemy as usize] = w.politics.ideology[owner as usize];
    reject(&mut w, &mut rt, owner, Action::TradeAdd { seller: "GER".into(), resource: "steel".into() });
    reject(&mut w, &mut rt, owner, Action::TradeAdd { seller: "POL".into(), resource: "unknown".into() });
    reject(&mut w, &mut rt, owner, Action::TradeCancel { seller: "POL".into(), resource: "steel".into() });
    w.commerce.trade.trades[owner as usize].push(crate::sim::Trade {
        seller: enemy,
        res: crate::sim::res::STEEL as u8,
        factories: 1,
        manual: true,
        sea: false,
    });
    exec(&mut w, &mut rt, owner, Action::TradeCancelResource { resource: "steel".into() });
    assert!(w.commerce.trade.trades[owner as usize].is_empty());
    exec(&mut w, &mut rt, owner, Action::DiplomacyRequest { target: "POL".into(), request: "military_access".into() });
    assert!(aoww_core::diplomacy::has_access(&w, owner, enemy));
    reject(&mut w, &mut rt, owner, Action::DiplomacyRequest { target: "POL".into(), request: "military_access".into() });
    w.diplomacy.pending_diplomacy.push(crate::diplomacy::DiplomaticRequest {
        from: enemy,
        to: owner,
        kind: crate::diplomacy::RequestKind::MilitaryAccess,
        expires: w.day + 14,
    });
    exec(&mut w, &mut rt, owner, Action::DiplomacyRespond { from: "POL".into(), request: "military_access".into(), accept: true });
    assert!(aoww_core::diplomacy::has_access(&w, enemy, owner));
    assert_eq!(rows(&w, owner, "diplomacy_requests")["total"], 2);
}

#[test]
fn player_operations_queries_are_scoped_paged_and_invalid_designs_atomic() {
    let (mut w, owner, _) = fixture();
    let mut rt = Runtime::default();
    let before = bytes(&w);
    for topic in ["construction", "trade", "air", "fleets", "diplomacy_requests", "aircraft_designs", "naval_designs", "doctrine_banks"] {
        let q = query(&w, owner, 0, &Query { topic: topic.into(), limit: Some(1), ..Default::default() }, None).unwrap();
        assert!(q["items"].as_array().unwrap().len() <= 1);
        assert!(!q.to_string().contains("checksum"));
    }
    assert_eq!(bytes(&w), before);
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::AircraftDesign { airframe: None, name: "bad".into(), modules: Default::default(), parent: Some(u32::MAX), mio: None },
    );
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::NavalDesign {
            hull: "not_a_hull".into(),
            name: "bad".into(),
            source: None,
            modules: Default::default(),
            upgrades: Default::default(),
            mio: None,
        },
    );
    reject(&mut w, &mut rt, owner, Action::NavalDesignObsolete { design: u32::MAX, obsolete: true });
    reject(&mut w, &mut rt, owner, Action::DoctrineUseBank { track: "not_a_track".into(), amount: 1.0 });
    reject(&mut w, &mut rt, owner, Action::FleetCreate { port: u32::MAX, ships: vec![u64::MAX] });
    reject(&mut w, &mut rt, owner, Action::FleetDisband { fleet_id: u32::MAX });
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn player_operations_real_json_designs_trade_and_restart() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let owner = data.tag("GER").unwrap();
    let seller = data.tag("SWE").unwrap();
    let c = owner as usize;
    w.session.human_country = Some(owner);
    w.research.researched[c].fill(true);
    w.air.experience[c] = 50_000;
    let mut rt = Runtime::default();
    let request: ActionRequest = serde_json::from_value(json!({
        "command_id":"real-aircraft", "player_revision":0,
        "action":{"kind":"aircraft_design","airframe":"small_plane_airframe_1","name":"JSON multirole",
            "modules":{"fixed_main_weapon_slot":"light_mg_2x","fixed_auxiliary_weapon_slot_1":"bomb_locks","engine_type_slot":"engine_2_1x"}}
    })).unwrap();
    let id = w.equipment.next_design_id;
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    let design = w.equipment.equipment_designs[c].iter().find(|d| d.id == id).unwrap();
    assert_eq!(design.kind, Some(crate::sim::EquipmentType::Fighter));
    assert!(w.air.experience[c] < 50_000);
    assert!(
        rows(&w, owner, "aircraft_designs")["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["id"] == id && d["missions"].as_array().unwrap().iter().any(|m| m == "close_air_support"))
    );
    let child = w.equipment.next_design_id;
    let derive: ActionRequest = serde_json::from_value(json!({
        "command_id":"real-derived-aircraft", "player_revision":rt.revision,
        "action":{"kind":"aircraft_design","parent":id,"name":"JSON improved engine","modules":{"engine_type_slot":"engine_3_1x"}}
    }))
    .unwrap();
    rt.execute(&mut w, owner, &derive).unwrap();
    assert_eq!(w.air.air_service.aircraft_design_profiles.iter().find(|p| p.design == child).unwrap().parent, id);
    let trade: ActionRequest = serde_json::from_value(json!({
        "command_id":"real-import", "player_revision":rt.revision,
        "action":{"kind":"trade_add","seller":"SWE","resource":"steel"}
    }))
    .unwrap();
    rt.execute(&mut w, owner, &trade).unwrap();
    assert!(w.commerce.trade.trades[c].iter().any(|t| t.seller == seller && t.res == crate::sim::res::STEEL as u8 && t.manual));
    let path = crate::testkit::TempSave::new("v138-player");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut restored, _) = crate::testkit::real_world(WarMode::None).unwrap();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut restarted = Runtime::from_world(&restored);
    let before = bytes(&restored);
    assert_eq!(restarted.execute(&mut restored, owner, &request).unwrap(), receipt);
    assert_eq!(bytes(&restored), before);
    assert_eq!(restored.air.air_service.aircraft_design_profiles.len(), w.air.air_service.aircraft_design_profiles.len());
    assert_eq!(rows(&restored, owner, "aircraft_designs")["total"], rows(&w, owner, "aircraft_designs")["total"]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn player_named_license_json_import_production_restart_and_atomic_refusal() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let seller = data.tag("GER").unwrap();
    let buyer = data.tag("POL").unwrap();
    w.research.researched[seller as usize].fill(true);
    w.air.experience[seller as usize] = 50_000;
    let modules = std::collections::BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "light_mg_2x".into()),
        ("engine_type_slot".into(), "engine_2_1x".into()),
    ]);
    let (design, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(seller),
        "small_plane_airframe_1",
        "License JSON source",
        &modules,
    )
    .unwrap();
    let mut rt = Runtime::default();
    w.session.human_country = Some(buyer);
    exec(&mut w, &mut rt, buyer, Action::LicenseAccessRequest { seller: "GER".into() });
    let request = w.commerce.equipment_market.production_licensing.requests.last().unwrap().id;
    reject(&mut w, &mut rt, buyer, Action::LicenseAccessReply { request, accept: true });
    w.session.human_country = Some(seller);
    exec(&mut w, &mut rt, seller, Action::LicenseAccessReply { request, accept: true });
    w.session.human_country = Some(buyer);
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"named-license-request","player_revision":rt.revision,
        "action":{"kind":"license_request","seller":"GER","source":{"kind":"equipment","design":design},"cost_factor":1.0}}))
    .unwrap();
    rt.execute(&mut w, buyer, &request).unwrap();
    let request_id = w.commerce.equipment_market.production_licensing.requests.last().unwrap().id;
    w.session.human_country = Some(seller);
    let reply: ActionRequest = serde_json::from_value(json!({"command_id":"named-license-reply","player_revision":rt.revision,
        "action":{"kind":"license_reply","request":request_id,"accept":true}}))
    .unwrap();
    let receipt = rt.execute(&mut w, seller, &reply).unwrap();
    let imported = w.commerce.equipment_market.production_licensing.imports.last().unwrap().clone();
    assert_ne!(imported.local_id, design);
    assert_eq!(
        w.air.air_service.aircraft_design_profiles.iter().find(|p| p.design == imported.local_id).unwrap().missions,
        w.air.air_service.aircraft_design_profiles.iter().find(|p| p.design == design).unwrap().missions
    );
    w.session.human_country = Some(buyer);
    w.production.production_lines[buyer as usize].iter_mut().for_each(|l| l.factories = 0);
    exec(&mut w, &mut rt, buyer, Action::ProductionDesignAdd { design: imported.local_id, factories: 1 });
    assert!(w.production.production_lines[buyer as usize].iter().any(|l| l.design_id == imported.local_id));
    reject(&mut w, &mut rt, buyer, Action::ProductionDesignAdd { design, factories: 1 });
    reject(&mut w, &mut rt, buyer, Action::LicenseCancel { license: imported.id });
    let query = rows(&w, buyer, "licenses");
    assert!(query["items"].as_array().unwrap().iter().any(|r| r["kind"] == "license" && r["local_design"] == imported.local_id));
    let path = crate::testkit::TempSave::new("v139-license-json");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut restored, _) = crate::testkit::real_world(WarMode::None).unwrap();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let before = bytes(&restored);
    let mut restarted = Runtime::from_world(&restored);
    assert_eq!(restarted.execute(&mut restored, seller, &reply).unwrap(), receipt);
    assert_eq!(bytes(&restored), before);
    restored.day += restored.st.defines.license_min_active_days;
    let cancel = ActionRequest {
        command_id: "named-license-cancel-after-restart".into(),
        player_revision: restarted.revision,
        action: Action::LicenseCancel { license: imported.id },
    };
    restarted.execute(&mut restored, buyer, &cancel).unwrap();
    assert!(!restored.commerce.equipment_market.production_licensing.imports.last().unwrap().active);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn player_named_lend_lease_json_query_save_replay_and_cancel() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let owner = data.tag("GER").unwrap();
    let receiver = data.tag("POL").unwrap();
    let enemy = data.tag("SOV").unwrap();
    w.session.human_country = Some(owner);
    crate::testkit::declare_fixture_war(&mut w, enemy, receiver);
    w.statecraft.world_tension.tension = 1000;
    w.research.researched[owner as usize].fill(true);
    w.air.experience[owner as usize] = 50_000;
    let modules = std::collections::BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "light_mg_2x".into()),
        ("engine_type_slot".into(), "engine_2_1x".into()),
    ]);
    let (model, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(owner),
        "small_plane_airframe_1",
        "Lend lease JSON source",
        &modules,
    )
    .unwrap();
    let mut rt = Runtime::default();
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"named-lend-lease","player_revision":0,
        "action":{"kind":"lend_lease","target":"POL","lines":[{"equipment":"fighter","model":model,"quantity":12,"frequency":"once"}]}}))
    .unwrap();
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    assert_eq!(
        aoww_core::sim::lend_lease::lend_lease(&w, aoww_types::CountryId(owner), aoww_types::CountryId(receiver)).unwrap().lines[0].model,
        model
    );
    let result = rows(&w, owner, "lend_lease");
    assert_eq!(result["items"][0]["lines"][0]["model"], model);
    let bad: LendLeaseOrder = serde_json::from_value(
        json!({"equipment":"fighter","model":model,"quantity":1,"production_share_per_mille":100,"frequency":"once"}),
    )
    .unwrap();
    reject(&mut w, &mut rt, owner, Action::LendLease { target: "POL".into(), lines: vec![bad] });
    assert!(
        serde_json::from_value::<LendLeaseOrder>(json!({"equipment":"fighter","quantity":1,"frequency":"once","pending":999})).is_err()
    );
    let path = crate::testkit::TempSave::new("v139-lend-lease-json");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut restored, _) = crate::testkit::real_world(WarMode::None).unwrap();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut restarted = Runtime::from_world(&restored);
    let before = bytes(&restored);
    assert_eq!(restarted.execute(&mut restored, owner, &request).unwrap(), receipt);
    assert_eq!(bytes(&restored), before);
    exec(&mut restored, &mut restarted, owner, Action::LendLeaseCancel { target: "POL".into() });
    assert!(aoww_core::sim::lend_lease::lend_lease(&restored, aoww_types::CountryId(owner), aoww_types::CountryId(receiver)).is_none());
    reject(&mut restored, &mut restarted, owner, Action::LendLeaseCancel { target: "POL".into() });
}

#[test]
fn player_ui_game_rules_query_validation_receipt_and_reload_preserve_native_choices() {
    let (mut w, owner, _) = fixture();
    std::sync::Arc::make_mut(&mut w.st).game_rules = std::sync::Arc::new(crate::game_rules::from_texts(
        &["allow_wargoals = { default = { name = DEFAULT } option = { name = ALWAYS } }".into()],
        &[],
    ));
    let mut rt = Runtime::default();
    let before = bytes(&w);
    let result = rows(&w, owner, "game_rules");
    assert!(result["items"].as_array().unwrap().iter().any(|row| row["rule"] == "allow_wargoals"));
    assert_eq!(bytes(&w), before);
    reject(&mut w, &mut rt, owner, Action::GameRuleSet { rule: "unknown".into(), option: "ALWAYS".into() });
    reject(&mut w, &mut rt, owner, Action::GameRuleSet { rule: "allow_wargoals".into(), option: "unknown".into() });
    let request = ActionRequest {
        command_id: "native-rules-ui".into(),
        player_revision: 0,
        action: Action::GameRuleSet { rule: "allow_wargoals".into(), option: "ALWAYS".into() },
    };
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    assert_eq!(crate::query::client::game_rule_options(&w)[0].1, "ALWAYS");
    let path = crate::testkit::TempSave::new("player-ui-rules");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.session.game_rules.clear();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let before = bytes(&restored);
    let mut restarted = Runtime::from_world(&restored);
    assert_eq!(restarted.execute(&mut restored, owner, &request).unwrap(), receipt);
    assert_eq!(bytes(&restored), before);
    assert_eq!(crate::query::client::game_rule_options(&restored)[0].1, "ALWAYS");
}

#[test]
fn factory_conversion_resolves_public_state_ids() {
    let (mut w, owner, _) = fixture();
    let id = crate::query::client::state_inspection(&w, 0).unwrap().id;
    assert_ne!(id, 0);
    let convert = |state| Action::FactoryConvert { state, to_military: true, count: 1 };
    let command = plan(&mut w, owner, &convert(id)).unwrap();
    assert!(matches!(command, Some(Command::Economy(crate::sim::EconomyCommand::ConvertFactories { state: 0, .. }))));
    assert!(plan(&mut w, owner, &convert(u32::MAX)).is_err());
}
