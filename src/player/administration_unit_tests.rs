use super::*;
use crate::player::{ActionRequest, Query, Runtime};
use crate::sim::{EquipmentType, WarMode};

fn fixture() -> (World, u16, u16) {
    let (mut w, data) = crate::testkit::coastal_world(WarMode::None);
    let owner = data.tag("GER").unwrap();
    let target = data.tag("POL").unwrap();
    w.session.human_country = Some(owner);
    set_civ(&mut w, 20);
    (w, owner, target)
}
fn set_civ(w: &mut World, civ: i32) {
    for state in 0..crate::testkit::state_count(w) {
        let [_, mil, dock] = crate::testkit::state_factories(w, state);
        crate::testkit::set_state_factories(w, state, civ, mil, dock);
    }
}
fn run(w: &mut World, rt: &mut Runtime, owner: u16, action: Value) -> (ActionRequest, Value) {
    let request = serde_json::from_value::<ActionRequest>(json!({"command_id":format!("administration-{}",rt.revision),
            "player_revision":rt.revision,"action":action}))
    .unwrap();
    let receipt = rt.execute(w, owner, &request).unwrap();
    (request, receipt)
}
fn reject(w: &mut World, rt: &mut Runtime, owner: u16, action: Value) {
    let request = serde_json::from_value::<ActionRequest>(json!({"command_id":format!("refuse-{}-{}",rt.revision,rt.cache.len()),
            "player_revision":rt.revision,"action":action}))
    .unwrap();
    let before = crate::testkit::world_bytes(w);
    let revision = rt.revision;
    assert!(rt.execute(w, owner, &request).is_err());
    assert_eq!(crate::testkit::world_bytes(w), before);
    assert_eq!(rt.revision, revision);
}
fn checkpoint_replay(w: &mut World, owner: u16, request: &ActionRequest, receipt: &Value, name: &str) {
    let path = crate::testkit::TempSave::new(name);
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let before = crate::testkit::world_bytes(w);
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let mut restarted = Runtime::from_world(&restored);
    assert_eq!(&restarted.execute(&mut restored, owner, request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&restored), before);
}

#[test]
fn quick_completion_hub_json_charges_refunds_rejects_foreign_and_replays_after_save() {
    let (mut w, owner, target) = fixture();
    let own = w.controller.iter().position(|&c| c == owner).unwrap() as u32;
    let foreign = w.controller.iter().position(|&c| c == target).unwrap() as u32;
    std::sync::Arc::make_mut(&mut w.st).hub[own as usize] = true;
    std::sync::Arc::make_mut(&mut w.st).hub[foreign as usize] = true;
    let slot = EquipmentType::Motorized.stock_slot().unwrap();
    let mut rt = Runtime::default();
    let cost = w.st.defines.supply_hub_full_motorization_truck_cost.round() as i64;
    w.controller[own as usize] = aoww_types::CountryId(target);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(target) })],
    );
    w.equipment.stockpiles[target as usize][slot] = 1000;
    run(&mut w, &mut rt, target, json!({"kind":"supply_hub_motorization","province":own,"level":2}));
    assert_eq!(w.equipment.stockpiles[target as usize][slot], 1000 - cost);
    w.controller[own as usize] = aoww_types::CountryId(owner);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) })],
    );
    let rows = crate::player::query(&w, owner, 0, &Query { topic: "supply_hubs".into(), ..Default::default() }, None).unwrap();
    assert!(
        rows["items"].as_array().unwrap().iter().any(|r| r["province"] == own && r["level"] == 0),
        "captured motorization belongs to its previous owner"
    );
    w.equipment.stockpiles[owner as usize][slot] = 1000;
    for (province, level) in [(foreign, 1), (u32::MAX, 1), (own, 3)] {
        reject(&mut w, &mut rt, owner, json!({"kind":"supply_hub_motorization","province":province,"level":level}));
    }
    reject(&mut w, &mut rt, owner, json!({"kind":"supply_hub_motorization","province":own,"level":2}));
    assert_eq!(w.logistics.hub_motorization_owner[own as usize], target);
    assert_eq!(w.equipment.stockpiles[target as usize][slot], 1000 - cost);
    w.controller[own as usize] = aoww_types::CountryId(target);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(target) })],
    );
    // Public retirement settles the old owner's physical allocation;
    // this fixture does not simulate a battle loss leaving zero held.
    run(&mut w, &mut rt, target, json!({"kind":"supply_hub_motorization","province":own,"level":0}));
    assert_eq!(w.equipment.stockpiles[target as usize][slot], 1000);
    w.controller[own as usize] = aoww_types::CountryId(owner);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) })],
    );
    let (request, receipt) = run(&mut w, &mut rt, owner, json!({"kind":"supply_hub_motorization","province":own,"level":2}));
    assert_eq!((w.logistics.hub_motorization[own as usize], w.equipment.stockpiles[owner as usize][slot]), (2, 1000 - cost));
    let before = crate::testkit::world_bytes(&w);
    let rows = crate::player::query(&w, owner, rt.revision, &Query { topic: "supply_hubs".into(), ..Default::default() }, None).unwrap();
    assert!(rows["items"].as_array().unwrap().iter().any(|r| r["province"] == own && r["level"] == 2));
    assert!(!rows["items"].as_array().unwrap().iter().any(|r| r["province"] == foreign));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    checkpoint_replay(&mut w, owner, &request, &receipt, "hub");
    reject(&mut w, &mut rt, owner, json!({"kind":"supply_hub_motorization","province":own,"level":2}));
    run(&mut w, &mut rt, owner, json!({"kind":"supply_hub_motorization","province":own,"level":0}));
    assert_eq!(w.equipment.stockpiles[owner as usize][slot], 1000);
    w.equipment.stockpiles[owner as usize][slot] = 0;
    reject(&mut w, &mut rt, owner, json!({"kind":"supply_hub_motorization","province":own,"level":1}));
}

#[test]
fn quick_completion_agency_cipher_json_runs_real_daily_commands_and_queries() {
    let (mut w, owner, target) = fixture();
    let st = std::sync::Arc::make_mut(&mut w.st);
    let defines = std::sync::Arc::make_mut(&mut st.defines);
    defines.agency_creation_days = 1;
    defines.agency_upgrade_days = 1;
    st.intel_data = std::sync::Arc::new(crate::intelligence::IntelData {
        agencies: vec![crate::intelligence::AgencyDef::default()],
        upgrades: vec![crate::intelligence::UpgradeDef {
            id: "quick_crypto".into(),
            branch: "cryptology".into(),
            factories_per_day: 5,
            new_operative_slots: vec![0],
            level_modifiers: vec![([("crypto_department_enabled".into(), 1.0), ("decryption_power".into(), 100.0)]).into()],
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut rt = Runtime::default();
    let tag = w.st.tags[target as usize].clone();
    reject(&mut w, &mut rt, owner, json!({"kind":"cipher","target":tag,"action":"start"}));
    set_civ(&mut w, 0);
    reject(&mut w, &mut rt, owner, json!({"kind":"agency_create"}));
    set_civ(&mut w, 20);
    run(&mut w, &mut rt, owner, json!({"kind":"agency_create"}));
    assert!(!w.people.agency[owner as usize].as_ref().unwrap().created);
    reject(&mut w, &mut rt, owner, json!({"kind":"agency_create"}));
    reject(&mut w, &mut rt, owner, json!({"kind":"agency_upgrade","upgrade":"quick_crypto"}));
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(w.people.agency[owner as usize].as_ref().unwrap().created);
    reject(&mut w, &mut rt, owner, json!({"kind":"agency_upgrade","upgrade":"missing"}));
    let (upgrade_request, upgrade_receipt) = run(&mut w, &mut rt, owner, json!({"kind":"agency_upgrade","upgrade":"quick_crypto"}));
    assert_eq!(w.people.agency[owner as usize].as_ref().unwrap().building, Some((0, 0)));
    checkpoint_replay(&mut w, owner, &upgrade_request, &upgrade_receipt, "agency");
    reject(&mut w, &mut rt, owner, json!({"kind":"agency_upgrade","upgrade":"quick_crypto"}));
    aoww_core::sim::world_day::step_day(&mut w);
    assert_eq!(w.people.agency[owner as usize].as_ref().unwrap().upgrades, vec![(0, 1)]);
    reject(&mut w, &mut rt, owner, json!({"kind":"agency_upgrade","upgrade":"quick_crypto"}));
    let own_tag = w.st.tags[owner as usize].clone();
    reject(&mut w, &mut rt, owner, json!({"kind":"cipher","target":own_tag,"action":"start"}));
    reject(&mut w, &mut rt, owner, json!({"kind":"cipher","target":tag,"action":"unknown"}));
    run(&mut w, &mut rt, owner, json!({"kind":"cipher","target":tag,"action":"start"}));
    reject(&mut w, &mut rt, owner, json!({"kind":"cipher","target":tag,"action":"start"}));
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(w.people.agency[owner as usize].as_ref().unwrap().ciphers.iter().find(|p| p.target == target).unwrap().points > 0);
    run(&mut w, &mut rt, owner, json!({"kind":"cipher","target":tag,"action":"stop"}));
    reject(&mut w, &mut rt, owner, json!({"kind":"cipher","target":tag,"action":"activate"}));
    let required = aoww_core::sim::cryptology::cipher_strength(&w, target) * 2;
    w.people.agency[owner as usize].as_mut().unwrap().ciphers.iter_mut().find(|p| p.target == target).unwrap().points = required;
    let (request, receipt) = run(&mut w, &mut rt, owner, json!({"kind":"cipher","target":tag,"action":"activate"}));
    assert_eq!(
        w.people.agency[owner as usize].as_ref().unwrap().ciphers.iter().find(|p| p.target == target).unwrap().active_days,
        w.st.defines.crypto_active_days
    );
    checkpoint_replay(&mut w, owner, &request, &receipt, "cipher");
    let before = crate::testkit::world_bytes(&w);
    let rows =
        crate::player::query(&w, owner, rt.revision, &Query { topic: "intelligence".into(), limit: Some(100), ..Default::default() }, None)
            .unwrap();
    assert!(rows["items"].as_array().unwrap().iter().any(|r| r["kind"] == "upgrade" && r["id"] == "quick_crypto" && r["level"] == 1));
    assert!(
        rows["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "cipher" && r["target"] == tag && r["active_days"] == w.st.defines.crypto_active_days)
    );
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn quick_completion_advisor_json_uses_real_identity_cost_gates_and_saved_receipts() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let owner = data.tag("GER").unwrap();
    w.session.human_country = Some(owner);
    w.politics.political_power[owner as usize] = 100_000;
    let q = Query { topic: "advisors".into(), search: "army_chief".into(), available_only: true, ..Default::default() };
    let before = crate::testkit::world_bytes(&w);
    let rows = crate::player::query(&w, owner, 0, &q, None).unwrap();
    let candidate = rows["items"].as_array().unwrap().iter().find(|r| r["slot"] == "army_chief").unwrap().clone();
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let mut rt = Runtime::default();
    let action = json!({"kind":"advisor_set","character":candidate["character"],"advisor":candidate["advisor"],"seat":0});
    for (field, value) in [("seat", json!(99)), ("character", json!("missing")), ("advisor", json!("missing"))] {
        let mut bad = action.clone();
        bad[field] = value;
        reject(&mut w, &mut rt, owner, bad);
    }
    let id = candidate["character"].as_str().unwrap().to_owned();
    w.people.characters[owner as usize].remove(&id);
    reject(&mut w, &mut rt, owner, action.clone());
    w.people.characters[owner as usize].insert(id);
    let pp = w.politics.political_power[owner as usize];
    w.politics.political_power[owner as usize] = 0;
    reject(&mut w, &mut rt, owner, action.clone());
    w.politics.political_power[owner as usize] = pp;
    let (request, receipt) = run(&mut w, &mut rt, owner, action.clone());
    assert_eq!(w.politics.political_power[owner as usize], pp - candidate["cost_hundredths"].as_i64().unwrap() as i32);
    assert!(w.politics.ideas[owner as usize].contains(&candidate["advisor"].as_str().unwrap().to_owned()));
    checkpoint_replay(&mut w, owner, &request, &receipt, "advisor");
    reject(&mut w, &mut rt, owner, action);
    let rows = crate::player::query(
        &w,
        owner,
        rt.revision,
        &Query { topic: "advisors".into(), search: candidate["advisor"].as_str().unwrap().into(), ..Default::default() },
        None,
    )
    .unwrap();
    assert!(rows["items"].as_array().unwrap().iter().any(|r| r["advisor"] == candidate["advisor"] && r["appointed"] == true));
}
