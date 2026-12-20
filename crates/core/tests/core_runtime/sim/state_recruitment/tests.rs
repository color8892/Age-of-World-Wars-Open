use aoww_core::sim::state_recruitment::test_support::{
    RecruitmentSourceSignature, mobilization_rate, recruitment_source_signature, recruitment_target, recruitment_target_with_rate,
};
use aoww_core::sim::{CountryId, World};
pub(crate) use aoww_core::testkit::regional::fixture;
use aoww_core::testkit::script;
use std::sync::Arc;
fn full(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("state-recruitment");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    aoww_core::save::read(&path).unwrap()
}
fn state_effect(w: &mut World, s: usize, body: &str) {
    let id = w.st.states[s].id;
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!("{id} = {{ add_state_modifier = {{ modifier = {{ {body} }} }} }}")),
        0,
    );
}
// Exercise the real day-book transition without an expensive multi-year world
// simulation. Each day also proves same-day repeated reconciliation is free.
fn elapse(w: &mut World, days: u32) {
    for _ in 0..days {
        let before = w.state_grid.state_recruitment.clone();
        w.day += 1;
        aoww_core::testkit::scenarios::reconcile_state_recruitment(w).unwrap();
        for (old, book) in before.iter().zip(&w.state_grid.state_recruitment) {
            assert!(book.spent_micro <= book.budget_micro);
            assert!(book.budget_micro <= (old.rate_micro_per_day.ceil() as u64).saturating_add(1));
        }
        let books = w.state_grid.state_recruitment.clone();
        let pools = (w.pools.manpower.clone(), w.countries.trickle_carry.clone());
        aoww_core::testkit::scenarios::reconcile_state_recruitment(w).unwrap();
        assert_eq!(w.state_grid.state_recruitment, books);
        assert_eq!((w.pools.manpower.clone(), w.countries.trickle_carry.clone()), pools);
    }
}
// Preserve the pre-reuse signature expression as an independent selection/order oracle.
fn original_recruitment_signature(w: &World) -> RecruitmentSourceSignature {
    RecruitmentSourceSignature {
        sources: (0..w.st.states.len())
            .map(|s| {
                Ok((
                    aoww_core::sim::world_map_state::state_holder(w, s),
                    recruitment_target(w, s)?.map(|r| r.target_micro),
                    mobilization_rate(w, s)?,
                ))
            })
            .collect(),
        reserves: w.pools.manpower.iter().copied().zip(w.countries.trickle_carry.iter().copied()).collect(),
        claims: w.state_grid.state_recruitment.iter().map(|b| b.claims.clone()).collect(),
    }
}

fn assert_original_recruitment_signature(w: &World) {
    let original = original_recruitment_signature(w);
    let candidate = recruitment_source_signature(w);
    let bits = |sources: Result<Vec<(u16, Option<u64>, f64)>, String>| {
        sources.map(|rows| rows.into_iter().map(|(holder, target, rate)| (holder, target, rate.to_bits())).collect::<Vec<_>>())
    };
    assert_eq!(bits(candidate.sources), bits(original.sources));
    assert_eq!(candidate.reserves, original.reserves);
    assert_eq!(candidate.claims, original.claims);
}

#[test]
fn signature_rate_reuse_preserves_fractional_raw_bits_and_report_projection() {
    let (mut w, s) = fixture();
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(0), true);
    Arc::make_mut(&mut w.st).states[s].manpower = 1;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = Some(0.000012345678912345);
    let original_rate = mobilization_rate(&w, s).unwrap();
    assert!(original_rate.fract() > 0.0);
    let (report, raw_rate) = recruitment_target_with_rate(&w, s).unwrap().unwrap();
    assert_eq!(raw_rate.to_bits(), original_rate.to_bits());
    assert_eq!(report.daily_rate_micro, original_rate.floor() as u64);
    assert_eq!(report.daily_rate_submicro_billionths, (original_rate.fract() * 1_000_000_000.0).floor() as u32);
    assert_eq!(aoww_core::sim::state_recruitment::state_recruitment_report(&w, 0, s).unwrap(), Some(report));
    assert_original_recruitment_signature(&w);
}

#[test]
fn signature_rate_reuse_keeps_none_zero_population_and_distinct_local_inputs() {
    let (mut w, s) = fixture();
    let other = (0..w.st.states.len()).find(|&i| aoww_core::sim::world_map_state::state_holder(&w, i) == 1).unwrap();
    for (state, holder) in [(s, 0), (other, 1)] {
        aoww_core::testkit::scenarios::set_state_core(&mut w, state, CountryId(holder), true);
        Arc::make_mut(&mut w.st).states[state].manpower = 1_000_000;
    }
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("signature_local_speed".into(), script("mobilization_speed = 0.75"));
    w.state_grid.state_dynamic_mods[other].insert("signature_local_speed".into());
    let first = recruitment_target_with_rate(&w, s).unwrap().unwrap().1;
    let second = recruitment_target_with_rate(&w, other).unwrap().unwrap().1;
    assert_ne!(first.to_bits(), second.to_bits());
    assert_original_recruitment_signature(&w);
    w.alive[1] = false;
    assert!(recruitment_target_with_rate(&w, other).unwrap().is_none());
    assert_eq!(mobilization_rate(&w, other).unwrap().to_bits(), 0.0f64.to_bits());
    assert_original_recruitment_signature(&w);
    Arc::make_mut(&mut w.st).states[s].manpower = 0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = None;
    assert!(recruitment_target_with_rate(&w, s).unwrap().is_some());
    assert_original_recruitment_signature(&w);
}

#[test]
fn signature_rate_reuse_preserves_original_error_priority() {
    for case in 0..5 {
        let (mut w, s) = fixture();
        let expected = match case {
            0 => {
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).max_non_core_manpower_factor = None;
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = None;
                "MAX_NON_CORE_MANPOWER_FACTOR"
            }
            1 => {
                w.state_grid.state_recruitment[s].claims.insert(0, u64::MAX);
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = None;
                "regional recruitment exceeds population"
            }
            2 => {
                let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
                data.visibility.dynamic_modifiers.insert("signature_unknown_local".into(), script("mobilization_speed = missing_source"));
                w.state_grid.state_dynamic_mods[s].insert("signature_unknown_local".into());
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = None;
                "BASE_MOBILIZATION_SPEED"
            }
            3 => {
                let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
                data.visibility.dynamic_modifiers.insert("signature_unknown_both".into(), script("mobilization_speed = missing_source"));
                w.countries.country_dynamic_mods[0].insert("signature_unknown_both".into());
                w.state_grid.state_dynamic_mods[s].insert("signature_unknown_both".into());
                "unresolved national mobilization_speed"
            }
            _ => {
                let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
                data.visibility
                    .dynamic_modifiers
                    .insert("signature_unknown_local_only".into(), script("mobilization_speed = missing_source"));
                w.state_grid.state_dynamic_mods[s].insert("signature_unknown_local_only".into());
                "unresolved local mobilization_speed"
            }
        };
        let error = original_recruitment_signature(&w).sources.unwrap_err();
        assert!(error.contains(expected), "case {case}: {error}");
        assert_original_recruitment_signature(&w);
    }
}

#[test]
fn signature_rate_reuse_tracks_actual_effect_source_changes_and_complete_header() {
    let (mut w, s) = fixture();
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(0), true);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "signature_rate_idea".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([("mobilization_speed".into(), 0.5)]),
            ..Default::default()
        },
    );
    let before = full(&w);
    assert_original_recruitment_signature(&w);
    assert_eq!(full(&w), before, "signature capture is read-only");
    let old_rate = w.state_grid.state_recruitment[s].rate_micro_per_day;
    w.day += 1;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ideas = signature_rate_idea"), 0);
    assert!(w.politics.ideas[0].iter().any(|id| id == "signature_rate_idea"));
    assert_ne!(w.state_grid.state_recruitment[s].rate_micro_per_day.to_bits(), old_rate.to_bits());
    assert_original_recruitment_signature(&w);
    state_effect(&mut w, s, "mobilization_speed = 0.25");
    assert_original_recruitment_signature(&w);
    let bytes = full(&w);
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes.clone()).unwrap();
    assert_eq!(full(&loaded), bytes);
    assert_original_recruitment_signature(&loaded);
    elapse(&mut w, 1);
    elapse(&mut loaded, 1);
    assert_eq!(full(&w), full(&loaded));
}

// Test-only projection: preserve the old expression above and inspect raw rate bits.
pub(crate) fn signature_rate_bits(w: &World, original: bool) -> Result<Vec<(u16, Option<u64>, u64)>, String> {
    let signature = if original { original_recruitment_signature(w) } else { recruitment_source_signature(w) };
    signature.sources.map(|rows| rows.into_iter().map(|(holder, target, rate)| (holder, target, rate.to_bits())).collect())
}
