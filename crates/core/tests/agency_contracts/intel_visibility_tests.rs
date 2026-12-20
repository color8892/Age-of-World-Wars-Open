//! Deferred country-intelligence source, query, sharing and raid behavior fixtures.
use aoww_core::intel_visibility::IntelCount;

use aoww_core::intel_visibility::IntelCountKind as Count;
use aoww_core::sim::{Agency, NONE, WarMode, World, cryptology, raids};
use aoww_core::testkit::contracts::country_intel_levels;
use aoww_core::testkit::contracts::expire_local_intel_state_modifiers;
use std::collections::BTreeMap;
use std::sync::Arc;

use aoww_core::testkit::script;
use aoww_core::testkit::visibility::{factors, fixture, idea};
fn equal(actual: [f64; 4], expected: [f64; 4]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-6, "{actual} != {expected}");
    }
}

#[test]
fn intel_visibility_diplomatic_openness_and_observer_modifiers_are_live_and_category_specific() {
    let mut w = fixture();
    equal(country_intel_levels(&w, 0, 1), [20.0, 10.0, 20.0, 10.0]);
    w.politics.ideology[1] = aoww_core::country_ai::Ideology::Fascism;
    idea(&mut w, 1, "trade", &[("civilian_intel_to_others", 40.0), ("navy_intel_to_others", 40.0)]);
    idea(&mut w, 0, "observers", &[("army_intel_factor", 0.25)]);
    equal(country_intel_levels(&w, 0, 1), [55.0, 12.5, 50.0, 10.0]);
    w.politics.ideas[1].clear();
    equal(country_intel_levels(&w, 0, 1), [15.0, 12.5, 10.0, 10.0]);
}

#[test]
fn intel_visibility_cipher_is_passive_only_at_full_break_and_active_is_capped() {
    let mut w = fixture();
    let threshold = aoww_core::sim::cryptology::cipher_strength(&w, 1).saturating_mul(2);
    w.people.agency[0] = Some(Agency {
        created: true,
        ciphers: vec![cryptology::CipherProgress { target: 1, points: threshold - 1, ..Default::default() }],
        ..Default::default()
    });
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).cipher, [0.0; 4]);
    w.people.agency[0].as_mut().unwrap().ciphers[0].points = threshold;
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).cipher, [10.0; 4]);
    w.people.agency[0].as_mut().unwrap().ciphers[0].active_days = 1;
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).cipher, [60.0; 4]);
    equal(country_intel_levels(&w, 0, 1), [80.0, 70.0, 80.0, 70.0]);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel_count(&w, 0, 1, Count::Divisions, 123), IntelCount::Exact(123));
    w.people.agency[0].as_mut().unwrap().ciphers[0].active_days = 0;
    w.people.agency[0].as_mut().unwrap().ciphers[0].points = 0;
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).cipher, [0.0; 4]);
}

#[test]
fn intel_visibility_legacy_encryption_ratio_consumes_raw_researched_technology() {
    let mut w = fixture();
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.tech).techs = vec![
        aoww_core::tech::Technology { id: "decoder".into(), ..Default::default() },
        aoww_core::tech::Technology { id: "encoder".into(), ..Default::default() },
    ];
    Arc::make_mut(&mut st.intel_data).visibility.technology_modifiers = BTreeMap::from([
        ("decoder".into(), BTreeMap::from([("decryption".into(), 1.0)])),
        ("encoder".into(), BTreeMap::from([("encryption".into(), 2.0)])),
    ]);
    w.research.researched = vec![vec![false; 2]; 4];
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).legacy_crypto, [0.0; 4]);
    w.research.researched[0][0] = true;
    w.research.researched[1][1] = true;
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).legacy_crypto, [10.0; 4]);
    w.research.researched[1][1] = false;
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).legacy_crypto, [30.0; 4]);
}

#[test]
fn intel_visibility_alliance_uses_the_highest_direct_value_once_per_category() {
    let mut w = fixture();
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    w.diplomacy.factions.leader[3] = Some(0);
    factors(&mut w, 2, "best", 1.0);
    factors(&mut w, 3, "less", 0.5);
    let intel = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1);
    equal(intel.direct, [20.0, 10.0, 20.0, 10.0]);
    equal(intel.alliance, [6.0, 3.0, 6.0, 3.0]);
    equal(intel.levels, [26.0, 13.0, 26.0, 13.0]);
    // An extra, less-informed faction member cannot re-share another member's bonus.
    w.diplomacy.factions.leader[3] = None;
    equal(country_intel_levels(&w, 0, 1), intel.levels);
    w.alive[2] = false;
    equal(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1).alliance, [0.0; 4]);
}

#[test]
fn intel_visibility_numeric_sharing_does_not_reveal_peer_contact_identities() {
    let mut w = fixture();
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    w.wars.declare(0, 1);
    w.wars.declare(2, 1);
    let province = w.controller.iter().enumerate().rfind(|(_, owner)| **owner == 1).unwrap().0 as u32;
    w.air.recon_intel.push(aoww_world::state::air_recon::ReconIntel {
        observer: 2,
        target: 1,
        pool_micro: [1_000_000_000_000; 4],
        last_day: w.day,
    });
    w.air.recon_spots.push(aoww_world::state::air_recon::ReconSpot {
        observer: 2,
        target: 1,
        location: province,
        naval: false,
        quality_micro: 1_000_000,
        last_day: w.day,
    });
    let intel = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1);
    assert!(intel.alliance.iter().all(|&n| n > 0.0));
    equal(intel.air_recon, [0.0; 4]);
    assert!(!aoww_core::sim::air_recon::air_recon_visible(&w, 0, province));
    assert!(aoww_core::sim::air_recon::air_recon_visible(&w, 2, province));
}

#[test]
fn intel_visibility_network_strength_and_untargeted_tokens_do_not_become_full_country_intel() {
    let mut w = fixture();
    let before = country_intel_levels(&w, 0, 1);
    w.people.agency[0] = Some(Agency {
        created: true,
        networks: vec![(1, 100)],
        tokens: vec!["token_army".into(), "token_airforce".into(), "token_civilian".into(), "token_navy".into()],
        ..Default::default()
    });
    equal(country_intel_levels(&w, 0, 1), before);
    assert!(!aoww_core::sim::intel_visibility::country_intel_capabilities(&w, 0, 1).exact_templates);
}

#[test]
fn intel_visibility_dynamic_values_and_unknown_enable_gates_fail_closed_even_with_a_faction() {
    let mut w = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("live".into(), script("enable = { always = yes } army_intel_factor = loss"));
    w.countries.country_dynamic_mods[0].insert("live".into());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { loss = -0.5 }"), 0);
    assert_eq!(country_intel_levels(&w, 0, 1)[1], 5.0);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_variable = loss"), 0);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    factors(&mut w, 2, "peer", 1.0);
    assert_eq!(country_intel_levels(&w, 0, 1)[1], 0.0);
    assert_eq!(aoww_core::sim::intel_visibility::country_intel_count(&w, 0, 1, Count::Divisions, 100), IntelCount::Unknown);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("live".into(), script("enable = { unsupported_visibility_gate = yes } army_intel_factor = 100"));
    assert_eq!(aoww_core::sim::intel_visibility::country_intel_count(&w, 0, 1, Count::Divisions, 100), IntelCount::Unknown);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("live".into(), script("enable = { always = no } army_intel_factor = 100"));
    assert!(country_intel_levels(&w, 0, 1)[1] > 10.0, "disabled modifier leaves the known base and faction source intact");
}

#[test]
fn intel_visibility_raid_intel_uses_category_level_instead_of_network_percentage() {
    let mut w = fixture();
    let raid_data = aoww_core::raids::RaidData::from_texts(&["test_category = { intel_source = army }"], &[
        "test_raid = { category = test_category target_type = { province = any } success_factors = { success = { base = 0 intel = { weight = 1 reference = 100 } } critical = { base = 0 } disaster = { base = 0 } } }"
    ]).unwrap();
    Arc::make_mut(&mut w.st).raids = Arc::new(raid_data);
    w.people.agency[0] = Some(Agency { created: true, networks: vec![(1, 100)], ..Default::default() });
    let raid = raids::ActiveRaid { actor: 0, victim: 1, target: w.capital[1].raw(), source: w.capital[0].raw(), ..Default::default() };
    assert!((aoww_core::script::raids::raid_chances(&w, &raid).unwrap()[0] - 0.1).abs() < 1e-6);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).categories[0].intel_source = aoww_core::raids::IntelSource::Civilian;
    assert!((aoww_core::script::raids::raid_chances(&w, &raid).unwrap()[0] - 0.2).abs() < 1e-6);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).categories[0].intel_source = aoww_core::raids::IntelSource::Air;
    assert!((aoww_core::script::raids::raid_chances(&w, &raid).unwrap()[0] - 0.1).abs() < 1e-6);
}

// Local state intelligence candidate: NOT_COMPILED / NOT_TESTED.
fn local_source(w: &mut World, state: usize, id: &str, body: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(id.into(), script(body));
    w.state_grid.state_dynamic_mods[state].insert(id.into());
}
fn foreign_state(w: &World, holder: u16) -> usize {
    (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == holder).unwrap()
}

#[test]
fn local_state_intel_enemy_scope_holder_and_country_boundary() {
    let mut w = fixture();
    let state = foreign_state(&w, 1);
    let country = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1);
    local_source(&mut w, state, "local", "enable={always=yes} local_intel_to_enemies=0.25");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(), country, "peace does not grant a local source");
    w.wars.declare(0, 1);
    let country = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1);
    let local = aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap();
    equal(local.levels, country.levels.map(|x| x + 25.0));
    assert_eq!(aoww_core::sim::intel_visibility::country_intel(&w, 0, 1), country, "local source never affects national intel");
    let other = foreign_state(&w, 2);
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 0, other).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 0, 2)
    );
    let same_holder = (0..w.st.states.len()).find(|&s| s != state && aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 0, same_holder).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 0, 1),
        "same country's other state has no source"
    );
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 0, 1),
        "actual alliance still excludes the source"
    );
    w.diplomacy.factions.leader[0] = None;
    w.diplomacy.factions.leader[1] = None;
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 2, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 2, 1),
        "neutral observer has no source"
    );
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 1, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 1, 1),
        "holder is exact"
    );
    let capital = w.st.states[state].capital as usize;
    w.controller[capital] = aoww_types::CountryId(2);
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 0, 2),
        "old holder's enemy is not new holder's enemy"
    );
    w.wars.declare(0, 2);
    equal(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap().levels, country_intel_levels(&w, 0, 2).map(|x| x + 25.0));
    assert_eq!(w.state_owner[state], 1, "legal ownership did not change");
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel_count(&w, 0, 1, state, Count::Divisions, 50),
        aoww_core::sim::intel_visibility::country_intel_count(&w, 0, 1, Count::Divisions, 50),
        "visitors keep their own national gates"
    );
}

#[test]
fn local_state_intel_sources_enable_remove_unknown_and_no_source_bits() {
    let mut w = fixture();
    let state = foreign_state(&w, 1);
    w.wars.declare(0, 1);
    let original = aoww_core::sim::intel_visibility::country_intel(&w, 0, 1);
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(), original);
    local_source(&mut w, state, "unrelated", "other_key=0.4");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(), original);
    local_source(&mut w, state, "disabled", "enable={always=no} local_intel_to_enemies=0.5");
    local_source(&mut w, state, "removed", "remove_trigger={ROOT={is_controlled_by=BBB}} local_intel_to_enemies=0.5");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(), original, "remove trigger binds actual STATE ROOT");
    local_source(&mut w, state, "unknown", "enable={unsupported_local_gate=yes} local_intel_to_enemies=0.5");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel_count(&w, 0, 1, state, Count::Production, 10), IntelCount::Unknown);
    assert!(!aoww_core::sim::intel_visibility::state_intel_capabilities(&w, 0, state).anti_air_reduction);
    w.state_grid.state_dynamic_mods[state].remove("unknown");
    local_source(&mut w, state, "unknown_number", "local_intel_to_enemies=missing_variable");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel_count(&w, 0, 1, state, Count::Production, 10), IntelCount::Unknown);
    w.state_grid.state_dynamic_mods[state].remove("unknown_number");
    for (id, body) in [
        ("unknown_remove", "remove_trigger={unsupported_local_gate=yes} local_intel_to_enemies=0.5"),
        ("nonfinite", "local_intel_to_enemies=NaN"),
    ] {
        local_source(&mut w, state, id, body);
        assert_eq!(aoww_core::sim::intel_visibility::state_intel_count(&w, 0, 1, state, Count::Production, 10), IntelCount::Unknown);
        w.state_grid.state_dynamic_mods[state].remove(id);
    }
    local_source(&mut w, state, "live", "enable={always=yes} remove_trigger={always=no} local_intel_to_enemies=0.25");
    assert_ne!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap().levels, original.levels);
    w.state_grid.state_dynamic_mods[state].remove("live");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(), original);
}

#[test]
fn local_state_intel_positive_negative_caps_and_invalid_state() {
    let mut w = fixture();
    let state = foreign_state(&w, 1);
    w.wars.declare(0, 1);
    local_source(&mut w, state, "positive", "local_intel_to_enemies=0.25");
    local_source(&mut w, state, "negative", "local_intel_to_enemies=-0.25");
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 0, 1),
        "cancelled sum preserves bits"
    );
    w.state_grid.state_dynamic_mods[state].remove("negative");
    local_source(&mut w, state, "upper", "local_intel_to_enemies=3.0");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap().levels, [100.0; 4]);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.country_maximums = [35.0; 4];
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap().levels, [35.0; 4]);
    w.state_grid.state_dynamic_mods[state].clear();
    local_source(&mut w, state, "lower", "local_intel_to_enemies=-3.0");
    assert_eq!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap().levels, [0.0; 4]);
    assert!(aoww_core::sim::intel_visibility::state_intel(&w, 0, usize::MAX).is_none());
    assert!(aoww_core::sim::intel_visibility::state_intel(&w, NONE, state).is_none());
    assert_eq!(aoww_core::sim::intel_visibility::state_intel_count(&w, 0, 1, usize::MAX, Count::Production, 10), IntelCount::Unknown);
    w.alive[1] = false;
    assert!(aoww_core::sim::intel_visibility::state_intel(&w, 0, state).is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires active native game data; centralized validation only")]
fn local_state_intel_native_active_source_root_and_change_of_holder() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("AOWW_REQUIRE_DATA: native dataset required");
    let ita = data.tag("ITA").unwrap();
    let ger = data.tag("GER").unwrap();
    let state = foreign_state(&w, ita);
    for (source, value) in [
        ("ITA_mafia_on_the_rise", 0.25),
        ("ITA_established_mafia", 0.15),
        ("CZE_sudetenland_paramilitaries_modifier", 0.10),
        ("CZE_enemy_intelligence_collaborators", 0.25),
        ("CZE_enemy_intelligence_collaborators_no_lar", 0.25),
    ] {
        assert_eq!(
            w.st.intel_data.visibility.dynamic_modifiers[source].get("local_intel_to_enemies").and_then(|v| v.as_f64()),
            Some(value)
        );
    }
    let id = "ITA_established_mafia";
    assert_eq!(w.st.intel_data.visibility.dynamic_modifiers[id].get("local_intel_to_enemies").and_then(|v| v.as_f64()), Some(0.15));
    w.wars.declare(ger, ita);
    w.state_grid.state_dynamic_mods[state].clear();
    let before = aoww_core::sim::intel_visibility::country_intel(&w, ger, ita);
    w.state_grid.state_dynamic_mods[state].insert(id.into());
    let after = aoww_core::sim::intel_visibility::state_intel(&w, ger, state).unwrap();
    for i in 0..4 {
        if before.modifier_valid[i] {
            assert_eq!(after.levels[i], (before.levels[i] + 15.0).clamp(0.0, w.st.intel_data.visibility.country_maximums[i]));
        }
    }
    let capital = w.st.states[state].capital as usize;
    w.controller[capital] = aoww_types::CountryId(ger);
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, ita, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, ita, ger),
        "native remove_trigger invalidates old controller source immediately"
    );
}

#[test]
fn local_state_intel_full_header_save_load_continue_one_eight_workers() {
    let mut initial = fixture();
    let state = foreign_state(&initial, 1);
    initial.wars.declare(0, 1);
    local_source(&mut initial, state, "save_local", "enable={always=yes} remove_trigger={always=no} local_intel_to_enemies=0.25");
    let path = aoww_core::testkit::TempSave::new("local-state-intel");
    aoww_core::sim::save_state::save_to(&initial, &path).unwrap();
    let mut loaded = fixture();
    loaded.st = initial.st.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(
        format!("{:?}", aoww_core::testkit::steps::save_header(&loaded)),
        format!("{:?}", aoww_core::testkit::steps::save_header(&initial))
    );
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&initial));
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&loaded, 0, state),
        aoww_core::sim::intel_visibility::state_intel(&initial, 0, state)
    );
    let run = |mut w: World, workers| {
        rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap().install(|| {
            for _ in 0..2 {
                aoww_core::sim::world_day::step_day(&mut w);
            }
            (
                aoww_core::sim::world_day::checksum(&w),
                aoww_core::testkit::world_bytes(&w),
                aoww_core::sim::intel_visibility::state_intel(&w, 0, state),
            )
        })
    };
    let expected = run(initial.clone(), 1);
    assert_eq!(run(initial, 8), expected);
    assert_eq!(run(loaded.clone(), 1), expected);
    assert_eq!(run(loaded, 8), expected);
}

#[test]
fn local_state_intel_remove_lifecycle_does_not_resurrect_after_restore() {
    let mut w = fixture();
    let state = foreign_state(&w, 1);
    let capital = w.st.states[state].capital as usize;
    w.wars.declare(0, 1);
    local_source(&mut w, state, "expire", "remove_trigger={ROOT={is_controlled_by=AAA}} local_intel_to_enemies=0.25");
    local_source(&mut w, state, "other_type", "remove_trigger={always=yes} unrelated=1");
    local_source(&mut w, state, "unknown_remove", "remove_trigger={unsupported_lifecycle=yes} local_intel_to_enemies=0.25");
    w.controller[capital] = aoww_types::CountryId(0);
    expire_local_intel_state_modifiers(&mut w);
    assert!(!w.state_grid.state_dynamic_mods[state].contains("expire"));
    assert!(w.state_grid.state_dynamic_mods[state].contains("other_type"));
    assert!(w.state_grid.state_dynamic_mods[state].contains("unknown_remove"));
    assert!(w.event_queue.script_reward_failures.iter().any(|(_, key)| key == "local_intel_to_enemies:unknown_remove_trigger"));
    w.state_grid.state_dynamic_mods[state].remove("unknown_remove");
    w.controller[capital] = aoww_types::CountryId(1);
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&w, 0, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&w, 0, 1),
        "false restored condition cannot resurrect erased attachment"
    );
    let path = aoww_core::testkit::TempSave::new("local-state-expiry");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = fixture();
    loaded.st = w.st.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert!(!loaded.state_grid.state_dynamic_mods[state].contains("expire"));
    expire_local_intel_state_modifiers(&mut loaded);
    assert_eq!(
        aoww_core::sim::intel_visibility::state_intel(&loaded, 0, state).unwrap(),
        aoww_core::sim::intel_visibility::country_intel(&loaded, 0, 1)
    );
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&w));
    local_source(&mut loaded, state, "daily_expire", "remove_trigger={always=yes} local_intel_to_enemies=0.25");
    aoww_core::sim::world_day::step_day(&mut loaded);
    assert!(!loaded.state_grid.state_dynamic_mods[state].contains("daily_expire"), "actual serial daily route expires the attachment");
    Arc::make_mut(&mut Arc::make_mut(&mut loaded.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("daily_expire".into(), script("remove_trigger={always=no} local_intel_to_enemies=0.25"));
    expire_local_intel_state_modifiers(&mut loaded);
    assert!(!loaded.state_grid.state_dynamic_mods[state].contains("daily_expire"), "changed definition cannot resurrect it either");
}
