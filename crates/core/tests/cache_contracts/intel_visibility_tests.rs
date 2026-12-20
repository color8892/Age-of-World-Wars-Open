use aoww_core::sim::intel_rules;
use aoww_core::sim::{Agency, World, cryptology};
use aoww_core::testkit::{
    script,
    visibility::{factors, fixture, idea},
};
use aoww_sim_intel::intel_visibility::NavalIntelMemo;
use std::sync::Arc;
/// The naval search memo gives the navy level and validity of `country_intel` bit for bit,
/// with alliance sharing, ciphers, legacy crypto, fail-closed modifiers and a dead country.
#[test]
fn naval_intel_memo_matches_country_intel_navy_bit_for_bit() {
    let mut w = fixture();
    w.politics.ideology[1] = aoww_core::country_ai::Ideology::Fascism;
    w.politics.ideology[3] = aoww_core::country_ai::Ideology::Communism;
    idea(&mut w, 1, "trade", &[("navy_intel_to_others", 13.0), ("encryption", 0.5)]);
    idea(&mut w, 0, "code", &[("decryption", 0.75)]);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    factors(&mut w, 2, "peer", 0.3);
    let threshold = aoww_core::sim::cryptology::cipher_strength(&w, 1).saturating_mul(2);
    w.people.agency[2] = Some(Agency {
        created: true,
        ciphers: vec![cryptology::CipherProgress { target: 1, points: threshold, active_days: 1, ..Default::default() }],
        ..Default::default()
    });
    let check = |w: &World| {
        // One memo for every pair, as one naval search tick shares it across observers.
        let mut memo = NavalIntelMemo::default();
        let mut prepared = NavalIntelMemo::default();
        let pairs: Vec<_> = (0..4u16).flat_map(|a| (0..4u16).map(move |b| (a, b))).collect();
        rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| prepared.prepare_search(intel_rules(), w, &pairs));
        for observer in 0..4u16 {
            for target in 0..4u16 {
                let full = aoww_core::sim::intel_visibility::country_intel(w, observer, target);
                let (level, valid) =
                    memo.navy_level(intel_rules(), w, aoww_core::sim::CountryId(observer), aoww_core::sim::CountryId(target));
                let (batch, known) =
                    prepared.navy_level(intel_rules(), w, aoww_core::sim::CountryId(observer), aoww_core::sim::CountryId(target));
                assert_eq!((batch.to_bits(), known), (level.to_bits(), valid));
                assert_eq!((level.to_bits(), valid), (full.levels[2].to_bits(), full.modifier_valid[2]), "{observer} -> {target}");
            }
        }
    };
    check(&w);
    // Compare the zero-contribution default and a nonzero custom rule
    // across observers and controller changes.
    let own = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_radar.fill(6);
    check(&w);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.sources.radar_country_coverage[2] = 9.0;
    assert!(aoww_core::testkit::steps::radar_intel_levels(&w, 0, 1)[2] > 0.0);
    check(&w);
    let capital = w.st.states[own].capital as usize;
    w.controller[capital] = aoww_core::sim::CountryId(2);
    check(&w);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("gate".into(), script("enable = { unsupported_visibility_gate = yes } navy_intel_factor = 1"));
    w.countries.country_dynamic_mods[2].insert("gate".into());
    check(&w);
    w.alive[3] = false;
    check(&w);
}
