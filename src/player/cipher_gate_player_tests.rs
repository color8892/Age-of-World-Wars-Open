//! App JSON command admission and persisted receipt coverage for current cipher gates.
//! Staged only: install as a child of player after the frozen candidate completes.
use super::*;
use crate::sim::{Agency, Operative, WarMode};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::testkit::strict_script as script;
fn fixture() -> World {
    let mut data = crate::testkit::grid_data(24, 3, &["AAA", "BBB", "CCC"], 0, 20);
    let mut intel = crate::intelligence::IntelData::default();
    intel.operations.push(crate::intelligence::OperationDef {
        id: "operation_capture_cipher".into(),
        operatives: 2,
        days: 75,
        visible: Some(script("NOT = { ROOT = { is_fully_decrypted = FROM } }")),
        costs: crate::intelligence::operation_costs::OperationCosts {
            equipment: crate::intelligence::operation_costs::CostEquipment {
                equipment: [("infantry_equipment".into(), 2)].into(),
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    });
    data.intel_data = Arc::new(intel);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 3, 0)), &data, WarMode::None, 1.0);
    w.session.human_country = Some(0);
    w.equipment.stockpiles[0][0] = 20;
    w.people.agency[0] = Some(Agency {
        created: true,
        operatives: (0..2).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    w
}
fn request(runtime: &Runtime, id: &str) -> ActionRequest {
    serde_json::from_value(json!({"command_id": id, "player_revision": runtime.revision,
        "action": {"kind": "intel_operation_prepare", "operation": "operation_capture_cipher", "target": "BBB", "operatives": [0, 1]}}))
    .unwrap()
}
fn rows(w: &World, owner: u16) -> Value {
    query(w, owner, 0, &Query { topic: "intel_operations".into(), target: Some(1), ..Default::default() }, None).unwrap()["items"].clone()
}

#[test]
fn cipher_gate_json_modern_full_hides_and_rejects_before_mutation() {
    let mut w = fixture();
    let mut runtime = Runtime::default();
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 100)];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 1.0 }"), 0);
    let before = crate::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(rows(&w, 0), json!([]));
    let action = request(&runtime, "cipher-full-reject");
    let revision = runtime.revision;
    assert!(runtime.execute(&mut w, 0, &action).unwrap_err().contains("cipher is already broken"));
    assert!(runtime.execute(&mut w, 0, &action).is_err(), "same rejected request remains rejected");
    assert_eq!(runtime.revision, revision);
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(w.equipment.stockpiles[0][0], 20);
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
}

#[test]
fn cipher_gate_json_owner_target_privacy_and_invalid_requests_remain_atomic() {
    let mut w = fixture();
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 1000)];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 0.3 }"), 0);
    let expected = rows(&w, 0);
    assert_eq!(expected[0]["available"], true);
    w.people.agency[1] = Some(Agency { created: true, decryption: vec![(0, 1000), (2, 777)], ..Default::default() });
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = CCC ratio = 1.0 }"), 1);
    let before = crate::testkit::world_bytes(&w);
    assert_eq!(rows(&w, 0), expected, "foreign cipher books do not alter or leak into the observer's row");
    assert_eq!(expected[0]["target"], "BBB");
    for key in ["ciphers", "decryption", "points", "last_ratio"] {
        assert!(expected[0].get(key).is_none());
    }
    let mut runtime = Runtime::default();
    let wrong_owner = request(&runtime, "cipher-wrong-owner");
    assert!(runtime.execute(&mut w, 1, &wrong_owner).unwrap_err().contains("not the active human country"));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let invalid_owner = request(&runtime, "cipher-invalid-owner");
    assert!(runtime.execute(&mut w, u16::MAX, &invalid_owner).is_err());
    for (i, payload) in [
        json!({"kind":"intel_operation_prepare","operation":"missing","target":"BBB","operatives":[0,1]}),
        json!({"kind":"intel_operation_prepare","operation":"operation_capture_cipher","target":"missing","operatives":[0,1]}),
        json!({"kind":"intel_operation_prepare","operation":"operation_capture_cipher","target":"AAA","operatives":[0,1]}),
        json!({"kind":"intel_operation_prepare","operation":"operation_capture_cipher","target":"BBB","operatives":[0,0]}),
    ]
    .into_iter()
    .enumerate()
    {
        let bad: ActionRequest = serde_json::from_value(
            json!({"command_id": format!("cipher-bad-{i}"), "player_revision": runtime.revision, "action": payload}),
        )
        .unwrap();
        assert!(runtime.execute(&mut w, 0, &bad).is_err());
        assert_eq!(crate::testkit::world_bytes(&w), before);
    }
}

struct TempSave(std::path::PathBuf);
impl TempSave {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        Self(std::env::temp_dir().join(format!(
            "aoww-cipher-json-{}-{now}-{}.aoww",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for TempSave {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn cipher_gate_json_partial_progress_fresh_reader_admits_once_and_replays_receipt() {
    let mut w = fixture();
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 1000)];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 0.3 }"), 0);
    let before = crate::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let path = TempSave::new();
    aoww_core::sim::save_state::save_to(&w, &path.0).unwrap();
    let mut loaded = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path.0).unwrap();
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    assert_eq!(rows(&loaded, 0)[0]["available"], true);
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    let mut runtime = Runtime::from_world(&loaded);
    let action = request(&runtime, "cipher-partial-accept");
    let receipt = runtime.execute(&mut loaded, 0, &action).unwrap();
    assert!(aoww_core::sim::cmd_intelligence::can_cancel_operation(&loaded, CountryId(0), 0, 1).is_ok());
    assert_eq!(loaded.equipment.stockpiles[0][0], 18);
    let accepted = crate::testkit::world_bytes(&loaded);
    assert_eq!(runtime.execute(&mut loaded, 0, &action).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), accepted);
    aoww_core::sim::save_state::save_to(&loaded, &path.0).unwrap();
    let mut restarted_world = fixture();
    aoww_core::sim::save_state::load_from(&mut restarted_world, &path.0).unwrap();
    let mut restarted = Runtime::from_world(&restarted_world);
    assert_eq!(restarted.execute(&mut restarted_world, 0, &action).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&restarted_world), accepted, "persistent receipt replay cannot reserve twice");
    assert_eq!(crate::testkit::world_bytes(&w), before, "fresh reader and writer leave source state unchanged");
}
