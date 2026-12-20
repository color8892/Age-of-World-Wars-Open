//! Native operation visibility keeps display scope separate from ambient hooks.
use crate::query::government::{country_intel_row, intelligence_panel, operation_display_visibility};
use aoww_core::intelligence::OperationDef;
use aoww_core::sim::{Agency, CipherProgress, Operative, WarMode};
use aoww_world::World;
use std::sync::Arc;

use aoww_core::testkit::strict_script as script;
fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(24, 3, &["AAA", "BBB", "CCC"], 0, 20);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 3, 0)), &data, WarMode::None, 1.0);
    w.people.agency[0] = Some(Agency {
        created: true,
        operatives: (0..3).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    w
}
fn network(w: &mut World, strength: u32) {
    let state = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(w, s) == 1).unwrap() as u16;
    w.intel.network_state.networks = vec![aoww_core::sim::intel_networks::GeographicNetwork {
        owner: 0,
        target: 1,
        quiet: true,
        nodes: vec![aoww_core::sim::intel_networks::NetworkNode { state, strength_micro: strength }],
        ..Default::default()
    }];
}
fn shown(w: &World, id: &str) -> bool {
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, w, Some(0));
    intelligence_panel(&aoww::query::RULES, w, &snap, 0, Some(1)).operations.iter().any(|row| row.key == id)
}

#[test]
fn operation_visibility_country_scope_masks_state_from_and_restores_unknown_context() {
    let mut w = fixture();
    network(&mut w, 25_010_000);
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = 0;
    let _hook = aoww_core::script::OnActionStateContext::enter(&w, Some(1));
    let mut op = OperationDef {
        id: "operation_infiltrate_civilian".into(),
        network_strength: 40,
        operatives: 2,
        visible: Some(script("ROOT = { tag = AAA } FROM = { tag = BBB } network_strength = { target = FROM value > 25 }")),
        ..Default::default()
    };
    assert_eq!(aoww_core::script::current_from_state(&w), Some(0));
    assert_eq!(aoww_core::script::current_from_from_state(&w), Some(1));
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(true));
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 2, &op), Some(false), "FROM follows this query's foreign target");
    assert_eq!(aoww_core::script::current_from_state(&w), Some(0));
    assert_eq!(aoww_core::script::current_from_from_state(&w), Some(1));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, 0));
    op.visible = Some(script("FROM = { unsupported_visibility = yes }"));
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), None);
    assert_eq!(aoww_core::script::current_from_state(&w), Some(0));
    assert_eq!(aoww_core::script::current_from_from_state(&w), Some(1));
    let mut other = fixture();
    other.event_queue.script_from_state = 2;
    {
        let _operation = aoww_core::script::OperationCountries::enter(&w);
        assert_eq!(aoww_core::script::current_from_state(&w), None);
        assert_eq!(aoww_core::script::current_from_from_state(&w), None);
        assert_eq!(aoww_core::script::current_from_state(&other), Some(2), "mask is scoped to World address");
        {
            let _nested = aoww_core::script::OperationCountries::enter(&other);
            assert_eq!(aoww_core::script::current_from_state(&other), None);
            assert_eq!(aoww_core::script::current_from_state(&w), Some(0));
        }
        assert_eq!(aoww_core::script::current_from_state(&w), None);
        assert_eq!(aoww_core::script::current_from_state(&other), Some(2));
    }
    assert_eq!(aoww_core::script::current_from_state(&w), Some(0));
    assert_eq!(aoww_core::script::current_from_from_state(&w), Some(1));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native operation visibility scripts")]
fn operation_visibility_native_rescue_uses_country_captor_despite_state_from() {
    let game = aoww_core::testkit::game_dir().expect("native operation visibility source");
    let data = aoww_core::intelligence::load(&game).unwrap();
    let op = data.operations[data.operation_index["operation_rescue_operative"]].clone();
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).clone_from(&data);
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = 0;
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    assert!(!shown(&w, &op.id));
    w.people.agency[0].as_mut().unwrap().operatives[2].captured = Some(1);
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(true));
    assert!(shown(&w, &op.id));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, 0), "query keeps ambient state context unchanged");
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 2, &op), Some(false), "third country is not the captor");
    w.people.agency[0].as_mut().unwrap().operatives[2].captured = Some(2);
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    assert!(!shown(&w, &op.id));
    w.people.agency[0].as_mut().unwrap().operatives[2].captured = None;
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    assert!(!shown(&w, &op.id));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native operation visibility scripts")]
fn operation_visibility_native_cipher_respects_tech_upgrade_and_modern_progress_priority() {
    let game = aoww_core::testkit::game_dir().expect("native operation visibility source");
    let data = aoww_core::intelligence::load(&game).unwrap();
    let op = data.operations[data.operation_index["operation_capture_cipher"]].clone();
    let upgrade = data.upgrades.iter().position(|u| u.id == "upgrade_form_department").expect("native cryptology upgrade") as u16;
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).clone_from(&data);
    let tech = Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech);
    tech.techs = vec![aoww_core::tech::Technology { id: "mechanical_computing".into(), ..Default::default() }];
    tech.id_to_index.clear();
    tech.id_to_index.insert("mechanical_computing".into(), 0);
    w.research.researched = vec![vec![false]; w.st.n_countries];
    network(&mut w, 25_010_000);
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    assert!(!shown(&w, &op.id));
    w.research.researched[0][0] = true;
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    w.people.agency[0].as_mut().unwrap().upgrades = vec![(upgrade, 0)];
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    w.people.agency[0].as_mut().unwrap().upgrades[0].1 = 1;
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(true));
    assert!(shown(&w, &op.id));
    network(&mut w, 25_000_000);
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    network(&mut w, 25_010_000);
    let full = aoww_sim_intel::cryptology::cipher_strength(&w, 1).saturating_mul(2);
    assert!(full > 0);
    w.people.agency[0].as_mut().unwrap().decryption = vec![(1, 1000)];
    assert_eq!(
        operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op),
        Some(false),
        "legacy full progress is used only without modern target record"
    );
    w.people.agency[0].as_mut().unwrap().ciphers = vec![CipherProgress { target: 1, points: full - 1, ..Default::default() }];
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(true));
    assert!(shown(&w, &op.id));
    w.people.agency[0].as_mut().unwrap().ciphers[0].points = full;
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    assert!(!shown(&w, &op.id));
    w.people.agency[0].as_mut().unwrap().decryption.clear();
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(false));
    w.people.agency[0].as_mut().unwrap().ciphers.clear();
    assert_eq!(operation_display_visibility(&aoww::query::RULES, &w, 0, 1, &op), Some(true));
    assert!(shown(&w, &op.id));
}

#[test]
fn operation_visibility_legacy_division_count_includes_detached_raid_and_return() {
    let mut w = fixture();
    let index = w.divisions.iter().position(|d| d.owner == 1 && d.strength > 0).unwrap();
    let before = country_intel_row(&aoww::query::RULES, &w, 1, 1).unwrap().divisions;
    let division = w.divisions.remove(index);
    let raid = aoww_core::sim::raids::ActiveRaid { actor: 1, victim: 0, division: Some(division), ..Default::default() };
    w.war.conflicts.active_raids.push(raid);
    assert_eq!(country_intel_row(&aoww::query::RULES, &w, 1, 1).unwrap().divisions, before);
    w.war.conflicts.active_raids[0].returning = true;
    assert_eq!(country_intel_row(&aoww::query::RULES, &w, 1, 1).unwrap().divisions, before, "a return journey remains deployed");
    w.war.conflicts.active_raids[0].actor = 2;
    assert_ne!(
        country_intel_row(&aoww::query::RULES, &w, 1, 1).unwrap().divisions,
        before,
        "foreign raid actor cannot contribute this country's division"
    );
    w.war.conflicts.active_raids[0].actor = 1;
    w.war.conflicts.active_raids[0].division.as_mut().unwrap().strength = 0;
    assert_ne!(country_intel_row(&aoww::query::RULES, &w, 1, 1).unwrap().divisions, before, "destroyed detached divisions are excluded");
}
