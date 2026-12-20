//! Current cipher completion agrees across script, visibility and authoritative admission.
use aoww_core::intelligence::operation_costs::{CostEquipment, OperationCosts};
use aoww_core::intelligence::{IntelData, OperationDef};
use aoww_core::sim::intel_preparation::plan_intel_preparation;
use aoww_core::sim::{Agency, CipherProgress, Command, CountryId, Operative, WarMode, World};
use aoww_core::testkit::intel_host;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use aoww_core::testkit::strict_script as script;
fn fixture() -> World {
    let mut intel = IntelData::default();
    intel.operations.push(OperationDef {
        id: "operation_capture_cipher".into(),
        operatives: 2,
        days: 75,
        visible: Some(script("NOT = { ROOT = { is_fully_decrypted = FROM } }")),
        costs: OperationCosts {
            equipment: CostEquipment { equipment: [("infantry_equipment".into(), 2)].into(), ..Default::default() },
            ..Default::default()
        },
        ..Default::default()
    });
    world_with_intel(intel)
}
fn world_with_intel(intel: IntelData) -> World {
    let mut data = aoww_core::testkit::grid_data(24, 3, &["AAA", "BBB", "CCC"], 0, 20);
    data.intel_data = Arc::new(intel);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 3, 0)), &data, WarMode::None, 1.0);
    w.session.human_country = Some(0);
    w.people.agency[0] = Some(Agency {
        created: true,
        operatives: (0..2).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    w.equipment.stockpiles[0][0] = 20;
    w
}
fn check(w: &World) -> Option<bool> {
    aoww_core::script::conditions::trigger(w, &script("is_fully_decrypted = BBB"), 0)
}
fn assert_rejected_unchanged(w: &mut World, index: usize) {
    let bytes = aoww_core::testkit::world_bytes(w);
    let checksum = aoww_core::sim::world_day::checksum(w);
    assert!(
        aoww_core::sim::cmd_intelligence::can_prepare_operation(w, CountryId(0), index, 1, &[0, 1])
            .unwrap_err()
            .to_string()
            .contains("cipher is already broken")
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: index,
            target: 1,
            operatives: vec![0, 1],
        })],
    );
    assert_eq!(aoww_core::testkit::world_bytes(w), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(w), checksum);
}

#[test]
fn cipher_gate_precedence_target_isolation_and_zero_strength_preserve_existing_trigger() {
    for (modern, legacy, expected) in
        [(None, 999, false), (None, 1000, true), (Some(false), 1000, false), (Some(true), 0, true), (Some(true), 999, true)]
    {
        let mut w = fixture();
        let full = aoww_core::sim::cryptology::cipher_strength(&w, 1).saturating_mul(2);
        assert!(full > 0);
        let agency = w.people.agency[0].as_mut().unwrap();
        agency.decryption = vec![(1, legacy), (2, 1000)];
        agency.ciphers = modern
            .map(|full_now| CipherProgress { target: 1, points: if full_now { full } else { full - 1 }, ..Default::default() })
            .into_iter()
            .collect();
        agency.ciphers.push(CipherProgress { target: 2, points: full, ..Default::default() });
        let before = aoww_core::testkit::world_bytes(&w);
        assert_eq!(aoww_core::sim::cryptology::cipher_fully_decrypted(&w, CountryId(0), 1), expected);
        assert_eq!(check(&w), Some(expected));
        assert!(
            !aoww_core::sim::cryptology::cipher_fully_decrypted(&w, CountryId(1), 0),
            "another owner does not borrow the observer's agency"
        );
        assert!(!aoww_core::sim::cryptology::cipher_fully_decrypted(&w, CountryId(u16::MAX), 1));
        assert!(!aoww_core::sim::cryptology::cipher_fully_decrypted(&w, CountryId(0), u16::MAX));
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script("is_fully_decrypted = missing_country"), 0), None);
        let state = w.st.states[0].id;
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script(&format!("{state} = {{ is_fully_decrypted = BBB }}")), 0), None);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    let mut w = fixture();
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.crypto_base_strength = 0;
    defines.crypto_strength_per_level = 0;
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 1000)];
    assert_eq!(check(&w), Some(true), "legacy fallback is preserved even with zero strength");
    w.people.agency[0].as_mut().unwrap().ciphers.push(CipherProgress { target: 1, points: 0, active_days: 1, ..Default::default() });
    assert_eq!(check(&w), Some(false), "existing modern positive-limit requirement is unchanged; active_days does not replace points");
}

#[test]
fn cipher_gate_actual_add_decryption_full_modern_rejects_before_escrow() {
    let mut w = fixture();
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 250)];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 1.0 }"), 0);
    assert_eq!(w.people.agency[0].as_ref().unwrap().decryption, vec![(1, 250)], "effect has not run the daily legacy synchronizer");
    assert_eq!(check(&w), Some(true));
    assert_rejected_unchanged(&mut w, 0);
    assert!(w.intel.preparation.bills.is_empty());
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert_eq!(w.equipment.stockpiles[0][0], 20);
}

#[test]
fn cipher_gate_actual_add_decryption_partial_modern_admits_despite_stale_legacy_full() {
    let mut w = fixture();
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 1000)];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 0.3 }"), 0);
    assert_eq!(check(&w), Some(false));
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), 0, 1, &[0, 1]).is_ok());
    let before = aoww_core::testkit::world_bytes(&w);
    for (owner, operation, target, slots) in [
        (u16::MAX, 0, 1, vec![0, 1]),
        (0, usize::MAX, 1, vec![0, 1]),
        (0, 0, u16::MAX, vec![0, 1]),
        (0, 0, 0, vec![0, 1]),
        (0, 0, 1, vec![0, 0]),
    ] {
        assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(owner), operation, target, &slots).is_err());
        aoww_core::testkit::assert_intelligence_matches_preview(
            &w,
            &Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(owner),
                operation,
                target,
                operatives: slots.clone(),
            }),
        );
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(owner),
                operation,
                target,
                operatives: slots,
            })],
        );
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: 0,
            target: 1,
            operatives: vec![0, 1],
        })],
    );
    assert!(aoww_core::sim::cmd_intelligence::can_cancel_operation(&w, CountryId(0), 0, 1).is_ok());
    assert_eq!(w.equipment.stockpiles[0][0], 18, "actual escrow was admitted exactly once");
    let accepted = aoww_core::testkit::world_bytes(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: 0,
            target: 1,
            operatives: vec![0, 1],
        })],
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), accepted, "duplicate preparation cannot pay twice");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 1.0 }"), 0);
}

struct TempSave(std::path::PathBuf);
impl TempSave {
    fn new() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        Self(std::env::temp_dir().join(format!(
            "aoww-cipher-gate-{}-{now}-{}.aoww",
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
fn cipher_gate_fresh_public_save_keeps_divergent_progress_and_all_decisions() {
    for full in [false, true] {
        let mut w = fixture();
        w.people.agency[0].as_mut().unwrap().decryption = vec![(1, if full { 100 } else { 1000 })];
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(if full { "add_decryption = { target = BBB ratio = 1.0 }" } else { "add_decryption = { target = BBB ratio = 0.3 }" }),
            0,
        );
        let before = aoww_core::testkit::world_bytes(&w);
        let checksum = aoww_core::sim::world_day::checksum(&w);
        let path = TempSave::new();
        aoww_core::sim::save_state::save_to(&w, &path.0).unwrap();
        let mut loaded = fixture(); // independent static/World construction, no clone reader
        aoww_core::sim::save_state::load_from(&mut loaded, &path.0).unwrap();
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
        assert_eq!(check(&loaded), Some(full));
        assert_eq!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&loaded, CountryId(0), 0, 1, &[0, 1]).is_ok(), !full);
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), before, "all queries are pure after load");
        if full {
            assert_rejected_unchanged(&mut loaded, 0);
        } else {
            let _ = aoww_core::sim::world_commands::apply_commands(
                &mut loaded,
                &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                    owner: CountryId(0),
                    operation: 0,
                    target: 1,
                    operatives: vec![0, 1],
                })],
            );
            assert!(aoww_core::sim::cmd_intelligence::can_cancel_operation(&loaded, CountryId(0), 0, 1).is_ok());
        }
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "public writer is pure");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native capture-cipher operation and phases")]
fn cipher_gate_native_visibility_and_real_phase_qualified_preparation_share_current_progress() {
    let game = aoww_core::testkit::game_dir().expect("native capture cipher source required");
    let intel = aoww_core::intelligence::load(&game).unwrap();
    let operation = intel.operation_index["operation_capture_cipher"];
    let upgrade = intel.upgrades.iter().position(|u| u.id == "upgrade_form_department").unwrap() as u16;
    let mut w = world_with_intel(intel);
    let tech = Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech);
    tech.techs = vec![aoww_core::tech::Technology { id: "mechanical_computing".into(), ..Default::default() }];
    tech.id_to_index.clear();
    tech.id_to_index.insert("mechanical_computing".into(), 0);
    w.research.researched = vec![vec![false]; w.st.n_countries];
    w.research.researched[0][0] = true;
    w.people.agency[0].as_mut().unwrap().upgrades = vec![(upgrade, 1)];
    aoww_core::testkit::completed_network_fixture(&mut w, CountryId(0), 1, &[]);
    assert!(aoww_core::sim::intel_networks::network_operation_strength(&w, CountryId(0), 1) >= 40);
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 1000)];
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 0.3 }"), 0);
    assert_eq!(check(&w), Some(false));
    let bill = plan_intel_preparation(&w, CountryId(0), operation as u16, 1, &[0, 1]).expect("actual native phase qualification");
    assert_eq!(bill.phases.len(), 3, "all three original phase groups have eligible choices");
    for phase in &bill.phases {
        let definition = &w.st.intel_data.phase_defs[phase];
        if let Some(requirements) = &definition.requirements {
            assert_eq!(
                intel_host().trigger_with_country_from(&w, requirements, CountryId(0), 1),
                Some(true),
                "{phase} is actually eligible"
            );
        }
    }
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), operation, 1, &[0, 1]).is_ok());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_decryption = { target = BBB ratio = 1.0 }"), 0);
    assert_eq!(check(&w), Some(true));
    assert_rejected_unchanged(&mut w, operation);
}
