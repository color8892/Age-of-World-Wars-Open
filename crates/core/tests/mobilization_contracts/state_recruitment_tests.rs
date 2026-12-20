//! Synthetic regression tests for funded regional recruitment.
use aoww_core::occupation_laws::{ResistanceComplianceKind, ResistanceComplianceModifier};
use aoww_core::occupation_runtime::{ActivePair, CountryPair, StateThresholdContext};
use aoww_core::occupation_thresholds::{ActiveThreshold, ActiveThresholds};
#[cfg(feature = "real-data-tests")]
use aoww_core::script::contract::state_recruitment_modifier;
use aoww_core::sim::StateRecruitmentReport;
use aoww_core::sim::state_recruitment::recruitment_sources;
use aoww_core::sim::{Command, ConscriptionLaw, CountryId, MANPOWER_PER_DIVISION, NONE, WarMode, World};
use aoww_core::testkit::contracts::add_direct_state_recruitment;
use aoww_core::testkit::contracts::set_conscription_law;
use aoww_core::testkit::contracts::state_recruitment_inputs_checked;
use aoww_core::testkit::scenarios::initialize_state_recruitment;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_sim_personnel::regional::inherit_recruitment_country;
use aoww_sim_personnel::regional::split_recruitment_claims;
#[cfg(feature = "real-data-tests")]
use std::collections::BTreeSet;
use std::sync::Arc;

use aoww_core::testkit::script;
fn pool(w: &World, c: usize) -> i128 {
    i128::from(w.pools.manpower[c]) * 1_000_000 + i128::from(w.countries.trickle_carry[c])
}
pub(crate) use aoww_core::testkit::regional::fixture;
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
fn target(w: &World, s: usize, c: u16) -> StateRecruitmentReport {
    aoww_core::sim::state_recruitment::state_recruitment_report(w, c, s).unwrap().unwrap()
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
fn mobilize_pending(w: &mut World, s: usize) {
    for _ in 0..10_000 {
        let report = target(w, s, aoww_core::sim::world_map_state::state_holder(w, s));
        if report.mobilized_micro >= report.target_micro {
            return;
        }
        elapse(w, 1);
    }
    panic!("bounded synthetic target did not mobilize at its configured daily rate");
}

#[test]
fn spent_reserve_law_down_then_up_cannot_reissue_claim() {
    let (mut w, s) = fixture();
    add_direct_state_recruitment(&mut w, s, 0.25).unwrap();
    assert_eq!(pool(&w, 0), 0, "new target is not an instant grant");
    mobilize_pending(&mut w, s);
    let before = target(&w, s, 0);
    assert!(before.target_micro > 0);
    assert_eq!(before.target_micro, before.mobilized_micro);
    w.pools.manpower[0] = 0;
    w.countries.trickle_carry[0] = 0;
    set_conscription_law(&mut w, CountryId(0), ConscriptionLaw::DisarmedNation);
    let down = target(&w, s, 0);
    assert!(down.target_micro < before.target_micro);
    assert_eq!(down.mobilized_micro, before.mobilized_micro);
    assert_eq!(pool(&w, 0), 0);
    set_conscription_law(&mut w, CountryId(0), ConscriptionLaw::ServiceByRequirement);
    assert_eq!(pool(&w, 0), 0);
    assert_eq!(target(&w, s, 0).mobilized_micro, before.mobilized_micro);
}
#[test]
fn changing_holder_cannot_charge_foreign_claim_or_reissue_it() {
    let (mut w, s) = fixture();
    add_direct_state_recruitment(&mut w, s, 0.25).unwrap();
    mobilize_pending(&mut w, s);
    let claim = target(&w, s, 0).mobilized_micro;
    w.pools.manpower[0] = 0;
    w.countries.trickle_carry[0] = 0;
    w.pools.manpower[1] = 17;
    w.countries.trickle_carry[1] = 0;
    let cap = w.st.states[s].capital as usize;
    w.controller[cap] = aoww_types::CountryId(1);
    w.pools.conscription_law[1] = ConscriptionLaw::DisarmedNation;
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(pool(&w, 1), 17_000_000);
    assert_eq!(target(&w, s, 1).mobilized_micro, claim);
    w.controller[cap] = aoww_types::CountryId(0);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(pool(&w, 0), 0);
    assert_eq!(target(&w, s, 0).mobilized_micro, claim);
}

#[test]
fn shared_pool_grants_precede_refunds_and_repeated_settlement_is_idempotent() {
    let (mut w, a) = fixture();
    let b = (0..w.st.states.len()).find(|&s| s != a).unwrap();
    assert!(a < b, "refund state must precede the funding state");
    let cap = w.st.states[b].capital as usize;
    w.controller[cap] = aoww_types::CountryId(0);
    aoww_core::testkit::diplomacy::set_state_core(&mut w, b, CountryId(0), true);
    Arc::make_mut(&mut w.st).states[b].manpower = 1000;
    w.state_grid.state_recruitment[a].direct_non_core = -1_000_000;
    let amount = target(&w, b, 0).target_micro;
    assert!(amount > 0);
    w.state_grid.state_recruitment[a].claims.insert(0, amount);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(w.state_grid.state_recruitment[a].claims.get(&0), Some(&amount), "unearned future grants cannot fund today's refund");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = Some(10.0);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    elapse(&mut w, 1);
    assert_eq!(pool(&w, 0), 0, "later grant must fund earlier refund in this settlement");
    assert!(w.state_grid.state_recruitment[a].claims.is_empty());
    assert_eq!(w.state_grid.state_recruitment[b].claims.get(&0), Some(&amount));
    let before = full(&w);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(full(&w), before);
}
#[test]
fn actual_state_effect_stacks_and_invalid_block_is_atomic() {
    let (mut w, s) = fixture();
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    state_effect(&mut w, s, "local_non_core_manpower = 0.25");
    assert_eq!(pool(&w, 0), 0);
    elapse(&mut w, 1);
    let one = target(&w, s, 0);
    state_effect(&mut w, s, "local_non_core_manpower = 0.25");
    let two = target(&w, s, 0);
    assert_eq!(two.local_non_core_millionths - one.local_non_core_millionths, 250_000);
    assert!(two.target_micro > one.target_micro);
    state_effect(&mut w, s, "local_non_core_manpower = -0.25");
    let back = target(&w, s, 0);
    assert_eq!(back.target_micro, one.target_micro);
    assert_eq!(back.mobilized_micro, one.mobilized_micro);
    let old = (w.state_grid.state_recruitment[s].direct_non_core, w.state_grid.state_recruitment[s].claims.clone(), pool(&w, 0));
    state_effect(&mut w, s, "local_non_core_manpower = 0.25 unknown_modifier = 4");
    assert_eq!((w.state_grid.state_recruitment[s].direct_non_core, w.state_grid.state_recruitment[s].claims.clone(), pool(&w, 0)), old);
    state_effect(&mut w, s, "local_non_core_manpower > 0.25");
    assert_eq!((w.state_grid.state_recruitment[s].direct_non_core, w.state_grid.state_recruitment[s].claims.clone(), pool(&w, 0)), old);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_state_modifier={modifier={local_non_core_manpower=0.25}}"), 0);
    assert_eq!((w.state_grid.state_recruitment[s].direct_non_core, w.state_grid.state_recruitment[s].claims.clone(), pool(&w, 0)), old);
}

#[test]
fn unknown_inputs_refuse_law_payment_and_all_regional_grants_atomically() {
    let (mut w, s) = fixture();
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    data.visibility.dynamic_modifiers.insert("recruitment_unknown".into(), script("local_non_core_manpower = missing_source"));
    w.state_grid.state_dynamic_mods[s].insert("recruitment_unknown".into());
    w.politics.political_power[0] = 100_000;
    let before = (w.pools.manpower.clone(), w.countries.trickle_carry.clone(), w.pools.conscription_law[0], w.politics.political_power[0]);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::Conscription { owner: CountryId(0), law: ConscriptionLaw::VolunteerOnly })],
    );
    assert_eq!(
        (w.pools.manpower.clone(), w.countries.trickle_carry.clone(), w.pools.conscription_law[0], w.politics.political_power[0]),
        before
    );
    let modifier = w.state_grid.state_recruitment[s].direct_non_core;
    assert!(add_direct_state_recruitment(&mut w, s, 0.25).is_err());
    assert_eq!(w.state_grid.state_recruitment[s].direct_non_core, modifier);
    w.state_grid.state_dynamic_mods[s].clear();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).max_non_core_manpower_factor = None;
    assert!(aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap_err().contains("MAX_NON_CORE"));
}

#[test]
fn static_compliance_raw_unknown_constants_and_absence_are_distinct() {
    let (mut w, s) = fixture();
    let before = (pool(&w, 0), w.state_grid.state_recruitment[s].claims.clone());
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    data.static_modifiers.insert("compliance_effect_base".into(), vec![("local_non_core_manpower".into(), 0.5)]);
    data.static_modifier_scripts.insert("compliance_effect_base".into(), script("local_non_core_manpower=unknown_static"));
    assert!(aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap_err().contains("compliance_effect_base"));
    assert_eq!((pool(&w, 0), w.state_grid.state_recruitment[s].claims.clone()), before, "raw unknown may not use a stale float projection");
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    data.static_modifier_scripts.insert("compliance_effect_base".into(), script("local_non_core_manpower=@a"));
    data.static_modifier_constants.insert(
        "compliance_effect_base".into(),
        std::collections::HashMap::from([("@a".into(), "@b".into()), ("@b".into(), "0.25".into())]),
    );
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(target(&w, s, 0).local_non_core_millionths, 250_000);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .static_modifier_constants
        .get_mut("compliance_effect_base")
        .unwrap()
        .insert("@b".into(), "@a".into());
    assert!(aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).is_err(), "constant cycles are unresolved");
    for invalid in ["local_non_core_manpower=NaN", "local_non_core_manpower > 0.25", "local_non_core_manpower={value=0.25}"] {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
            .static_modifier_scripts
            .insert("compliance_effect_base".into(), script(invalid));
        assert!(aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).is_err(), "malformed selected static source must fail");
    }
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .static_modifier_scripts
        .insert("compliance_effect_base".into(), script("local_factories=unknown_irrelevant"));
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(target(&w, s, 0).local_non_core_millionths, 0, "known raw absence overrides stale numeric metadata");
}
#[test]
fn law_and_threshold_use_one_funded_ledger() {
    let (mut w, s) = fixture();
    let definition = ResistanceComplianceModifier {
        id: "fixture_threshold".into(),
        kind: Some(ResistanceComplianceKind::StateCompliance),
        threshold: Some(0.0),
        margin: Some(0.0),
        threshold_raw: Some(0),
        margin_raw: Some(0),
        is_dynamic: false,
        visible: None,
        enabled: None,
        on_enable: None,
        on_disable: None,
        state_modifier: Some(script("recruitable_population_factor = 0.5")),
        script: Default::default(),
    };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).occupation_laws).resistance_compliance.insert("fixture_threshold".into(), definition);
    let pair = CountryPair { occupier: 0, occupied: 1 };
    let active = ActiveThresholds::from_entries(vec![ActiveThreshold { id: "fixture_threshold".into(), threshold_raw: 0 }]).unwrap();
    w.occupation.occupation_runtime.states[s].thresholds =
        Some(StateThresholdContext { countries: Some(pair), active: ActivePair { resistance: Default::default(), compliance: active } });
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(pool(&w, 0), 0);
    elapse(&mut w, 1);
    let first = target(&w, s, 0);
    assert!(first.target_micro > first.mobilized_micro);
    assert_eq!(pool(&w, 0), i128::from(first.mobilized_micro));
    set_conscription_law(&mut w, CountryId(0), ConscriptionLaw::AllAdultsServe);
    let second = target(&w, s, 0);
    assert!(second.target_micro > first.target_micro);
    assert_eq!(pool(&w, 0), i128::from(first.mobilized_micro), "a new law changes target but cannot refill the day's spent budget");
    elapse(&mut w, 1);
    assert_eq!(pool(&w, 0), i128::from(first.mobilized_micro) + 100_000_000);
    let before = pool(&w, 0);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(pool(&w, 0), before);
}
#[test]
fn split_inherit_and_retire_keep_regional_claims() {
    let (mut w, s) = fixture();
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    elapse(&mut w, 1);
    let before = target(&w, s, 0).mobilized_micro;
    assert!(before > 0);
    split_recruitment_claims(&mut w, 0, 1, 0.4);
    assert_eq!(w.state_grid.state_recruitment[s].claims.values().copied().sum::<u64>(), before);
    inherit_recruitment_country(&mut w, 1, 0).unwrap();
    assert_eq!(w.state_grid.state_recruitment[s].claims.get(&0), Some(&before));
    clear_dynamic_country_state(&mut w, 0);
    assert_eq!(w.state_grid.state_recruitment[s].claims.get(&NONE), Some(&before));
    assert!(!w.state_grid.state_recruitment[s].claims.contains_key(&0));
}
#[test]
fn full_header_replay_one_eight_preserves_claims() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let s = (0..w.st.states.len()).find(|&i| aoww_core::sim::world_map_state::state_holder(&w, i) == 0).unwrap();
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s, CountryId(0), false);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    add_direct_state_recruitment(&mut w, s, 0.25).unwrap();
    let bytes = full(&w);
    let mut b = w.clone();
    aoww_core::testkit::load_complete(&mut b, bytes.clone()).unwrap();
    assert_eq!(full(&b), bytes);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut b));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&b));
    assert_eq!(full(&w), full(&b));
}

#[test]
fn initial_claims_include_fielded_and_floor_preserves_fraction_above_minimum() {
    let (mut w, s) = fixture();
    w.divisions.clear();
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s, CountryId(0), true);
    Arc::make_mut(&mut w.st).states[s].manpower = 2_000_020;
    w.pools.conscription_law[0] = ConscriptionLaw::LimitedConscription;
    w.state_grid.state_recruitment.fill(Default::default());
    initialize_state_recruitment(&mut w);
    let report = target(&w, s, 0);
    assert_eq!(report.target_micro, 50_000_500_000);
    assert_eq!(report.mobilized_micro, report.target_micro);
    assert_eq!(pool(&w, 0), 50_000_500_000, "the initial floor must not discard a fraction above 50k");
    // A larger counted deployed force reduces only free reserve; the funded claim remains.
    let (mut w, s) = fixture();
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s, CountryId(0), true);
    w.state_grid.state_recruitment.fill(Default::default());
    let n = w.divisions.iter().filter(|d| d.owner == 0).count() as i128;
    initialize_state_recruitment(&mut w);
    let report = target(&w, s, 0);
    assert_eq!(report.mobilized_micro, report.target_micro);
    let expected = (i128::from(report.target_micro) - n * i128::from(MANPOWER_PER_DIVISION) * 1_000_000).max(50_000_000_000);
    assert_eq!(pool(&w, 0), expected);
}

#[cfg(feature = "real-data-tests")]
#[test]
fn native_hol_focus_state_modifier_recruits_and_survives_header_one_eight() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("installed native HOL producer required");
    let hol = data.tag("HOL").unwrap();
    let ins = data.tag("INS").unwrap();
    let c = hol as usize;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::SetHumanCountry { owner: CountryId(hol) }),
            Command::Country(aoww_core::sim::CountryCommand::ManualFocus { owner: CountryId(hol) }),
        ],
    );
    aoww_core::sim::world_day::step_day(&mut w);
    // Explicit midcampaign political fixture: actual annex effect, not a direct
    // ledger write or manufactured reserve. This also exercises the successor pool.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("annex_country = { target = INS }"), hol);
    assert!(!w.alive[ins as usize]);
    assert_eq!(pool(&w, ins as usize), 0);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    let state = (0..w.st.states.len())
        .filter(|&s| {
            aoww_core::sim::world_map_state::state_has_core(&w, CountryId(ins), s)
                && !aoww_core::sim::world_map_state::state_has_core(&w, CountryId(hol), s)
                && aoww_core::sim::world_map_state::state_holder(&w, s) == hol
        })
        .max_by_key(|&s| w.st.states[s].manpower)
        .expect("native INS noncore colony under HOL holder");
    let tree = w.focus.tree[c].expect("naturally selected native HOL tree");
    let index = w.st.focus.trees[tree]
        .focuses
        .iter()
        .position(|f| f.id == "HOL_expand_the_colonial_army" || f.id == "HOL_expand_the_colonial_army_taog")
        .unwrap();
    fn prerequisites(w: &mut World, c: usize, t: usize, i: usize, seen: &mut BTreeSet<usize>) {
        assert!(seen.insert(i));
        let groups = w.st.focus.trees[t].focuses[i].prerequisites.clone();
        for group in groups {
            let p = group
                .into_iter()
                .find(|&p| w.st.focus.trees[t].focuses[p as usize].exclusive.iter().all(|&x| !w.focus.done[c][x as usize]))
                .unwrap() as usize;
            prerequisites(w, c, t, p, seen);
            w.focus.done[c][p] = true;
        }
        seen.remove(&i);
    }
    prerequisites(&mut w, c, tree, index, &mut BTreeSet::new());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::CancelFocus { owner: CountryId(hol) }),
            Command::Country(aoww_core::sim::CountryCommand::ManualFocus { owner: CountryId(hol) }),
        ],
    );
    assert!(aoww_core::sim::world_technology::focus_available(&w, CountryId(hol), index as u16));
    let days = w.st.focus.trees[tree].focuses[index].days;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::StartFocus { owner: CountryId(hol), focus: index as u16 })],
    );
    assert_eq!(w.focus.current[c], Some((index as u16, 0)));
    // The prerequisite completion and near-completion are explicit test fixtures;
    // the actual native completion_reward is the sole direct-modifier producer.
    w.focus.current[c] = Some((index as u16, days - 1));
    let before = aoww_core::sim::state_recruitment::state_recruitment_report(&w, hol, state).unwrap().unwrap();
    let reserve = pool(&w, c);
    let before_direct = w.state_grid.state_recruitment[state].direct_non_core;
    assert!(w.st.intel_data.static_modifier_scripts["compliance_effect_base"].get("local_non_core_manpower").is_none());
    assert_eq!(
        w.st.intel_data.static_modifier_scripts["compliance_effect"].get("local_non_core_manpower").and_then(|v| v.as_str()),
        Some("0.18")
    );
    let expected_local = |w: &World| {
        ((w.state_grid.state_recruitment[state].direct_non_core as f64 / 1_000_000.0
            + state_recruitment_modifier(w, CountryId(hol), state).unwrap()
            + f64::from(0.18_f32) * f64::from(w.occupation.state_compliance[state]) / 10_000.0)
            * 1_000_000.0)
            .round() as i64
    };
    assert_eq!(before.local_non_core_millionths, expected_local(&w));
    let bytes = full(&w);
    let mut reopened = w.clone();
    aoww_core::testkit::load_complete(&mut reopened, bytes).unwrap();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut reopened));
    assert_eq!(full(&w), full(&reopened));
    assert!(w.focus.done[c][index]);
    let after = aoww_core::sim::state_recruitment::state_recruitment_report(&w, hol, state).unwrap().unwrap();
    assert_eq!(w.state_grid.state_recruitment[state].direct_non_core - before_direct, 250_000);
    assert_eq!(after.local_non_core_millionths, expected_local(&w));
    assert!(after.target_micro > before.target_micro);
    assert!(after.target_micro > after.mobilized_micro, "native reward leaves a real unfulfilled target for daily mobilization");
    assert!(after.daily_spent_micro <= after.daily_budget_micro);
    let _reserve_before_native_reward = reserve;
    let bytes = full(&w);
    let mut resumed = w.clone();
    aoww_core::testkit::load_complete(&mut resumed, bytes).unwrap();
    one.install(|| aoww_core::sim::world_day::step_day(&mut w));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut resumed));
    assert_eq!(full(&w), full(&resumed));
    let later = target(&w, state, hol);
    assert!(later.own_mobilized_micro > after.own_mobilized_micro, "elapsed daily work actually funds the native reward's pending target");
    assert!(later.own_mobilized_micro - after.own_mobilized_micro <= after.daily_rate_micro.saturating_add(1));
}

#[test]
fn paid_conscription_and_direct_speed_obey_elapsed_daily_budget_country_state_and_negative_bounds() {
    let (mut w, s) = fixture();
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s, CountryId(0), true);
    w.pools.conscription_law[0] = ConscriptionLaw::DisarmedNation;
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "mobilization_country".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([("mobilization_speed".into(), 0.5)]),
            ..Default::default()
        },
    );
    w.politics.ideas[0].push("mobilization_country".into());
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, 0);
    state_effect(&mut w, s, "mobilization_speed = 1");
    w.politics.political_power[0] = 100_000;
    let pp = w.politics.political_power[0];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::Conscription {
            owner: CountryId(0),
            law: ConscriptionLaw::LimitedConscription,
        })],
    );
    assert_eq!(w.pools.conscription_law[0], ConscriptionLaw::LimitedConscription);
    assert_eq!(w.politics.political_power[0], pp - w.st.defines.conscription_upgrade_cost_pp);
    let report = target(&w, s, 0);
    assert_eq!(report.target_micro, 25_000_000_000);
    assert_eq!(report.daily_rate_micro, 250_000_000);
    assert_eq!(report.daily_rate_submicro_billionths, 0);
    assert_eq!(pool(&w, 0), 0);
    for _ in 0..5 {
        aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
        assert_eq!(pool(&w, 0), 0);
    }
    elapse(&mut w, 1);
    assert_eq!(pool(&w, 0), 250_000_000);
    assert_eq!(target(&w, s, 0).daily_spent_micro, 250_000_000);
    state_effect(&mut w, s, "mobilization_speed = -4");
    elapse(&mut w, 1);
    assert_eq!(pool(&w, 0), 250_000_000, "negative combined speed clamps to zero, without taking deployed claims");
    state_effect(&mut w, s, "mobilization_speed = 4");
    elapse(&mut w, 1);
    assert_eq!(pool(&w, 0), 500_000_000);
    let before = pool(&w, 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::Conscription { owner: CountryId(0), law: ConscriptionLaw::VolunteerOnly })],
    );
    assert_eq!(pool(&w, 0), before, "a second law cannot manufacture another same-day quota");
}

#[test]
fn fractional_daily_mobilization_and_new_population_target_preserve_budget_through_header() {
    let (mut w, s) = fixture();
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s, CountryId(0), true);
    Arc::make_mut(&mut w.st).states[s].manpower = 1;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = Some(0.00005);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    elapse(&mut w, 3);
    assert_eq!(pool(&w, 0), 1);
    assert!((w.state_grid.state_recruitment[s].budget_fraction - 0.5).abs() < 1e-8);
    let bytes = full(&w);
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    for state in [&mut w, &mut loaded] {
        elapse(state, 1);
        assert_eq!(pool(state, 0), 2);
    }
    assert_eq!(full(&w), full(&loaded));
    // Population changes update the future rate and target but cannot claim all
    // the previously elapsed days using today's larger population.
    let prior = pool(&w, 0);
    Arc::make_mut(&mut w.st).states[s].manpower = 1_000_000;
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(pool(&w, 0), prior);
    elapse(&mut w, 1);
    assert_eq!(pool(&w, 0) - prior, 500_000);
}

#[test]
fn capture_and_recapture_do_not_transfer_or_refill_another_holders_daily_budget() {
    let (mut w, s) = fixture();
    add_direct_state_recruitment(&mut w, s, 0.25).unwrap();
    elapse(&mut w, 1);
    let claims = w.state_grid.state_recruitment[s].claims.clone();
    let spent = w.state_grid.state_recruitment[s].spent_micro;
    let capital = w.st.states[s].capital as usize;
    w.pools.manpower[1] = 0;
    w.countries.trickle_carry[1] = 0;
    w.controller[capital] = aoww_types::CountryId(1);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(pool(&w, 1), 0);
    w.controller[capital] = aoww_types::CountryId(0);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(w.state_grid.state_recruitment[s].claims, claims);
    assert_eq!(w.state_grid.state_recruitment[s].spent_micro, spent);
    assert!(w.state_grid.state_recruitment[s].budget_micro <= spent);
}

#[test]
fn mobilization_and_truck_native_define_routes_are_strict_and_have_custom_scalar_witnesses() {
    let sections = std::collections::HashMap::from([
        ("NCOUNTRY".into(), std::collections::HashMap::from([("BASE_MOBILIZATION_SPEED".into(), "0.37".into())])),
        (
            "NSUPPLY".into(),
            std::collections::HashMap::from([("TRUCK_ATTRITION".into(), "0.017".into()), ("TRUCK_ATTRITION_FACTOR".into(), "0.42".into())]),
        ),
    ]);
    let rules = aoww_core::defines::from_sections(&sections).unwrap();
    assert_eq!(rules.base_mobilization_speed, Some(0.37));
    assert_eq!(rules.truck_natural_attrition, Some(0.017));
    assert_eq!(rules.truck_natural_attrition_factor, Some(0.42));
    assert_eq!(aoww_core::defines::from_sections(&Default::default()).unwrap().base_mobilization_speed, None);
    for value in ["NaN", "inf", "-0.01", "not_a_number"] {
        let sections = std::collections::HashMap::from([(
            "NCOUNTRY".into(),
            std::collections::HashMap::from([("BASE_MOBILIZATION_SPEED".into(), value.into())]),
        )]);
        assert!(aoww_core::defines::from_sections(&sections).is_err());
    }
    let (mut w, _) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).base_mobilization_speed = None;
    let before = (w.pools.manpower.clone(), w.countries.trickle_carry.clone(), w.state_grid.state_recruitment.clone());
    assert!(aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap_err().contains("BASE_MOBILIZATION_SPEED"));
    assert_eq!((w.pools.manpower.clone(), w.countries.trickle_carry.clone(), w.state_grid.state_recruitment.clone()), before);
}

#[cfg(feature = "real-data-tests")]
#[test]
fn native_mobilization_and_truck_rates_are_read_from_canonical_sections() {
    let dir = aoww_core::testkit::game_dir().expect("installed defines REQUIRED");
    let sections = aoww_core::defines::read_sections(&dir.join("common/defines"));
    assert_eq!(sections["NCOUNTRY"]["BASE_MOBILIZATION_SPEED"].parse::<f64>().unwrap(), 0.01);
    assert_eq!(sections["NSUPPLY"]["TRUCK_ATTRITION"].parse::<f64>().unwrap(), 0.003);
    assert_eq!(sections["NSUPPLY"]["TRUCK_ATTRITION_FACTOR"].parse::<f64>().unwrap(), 0.65);
    let rules = aoww_core::defines::from_sections(&sections).unwrap();
    assert_eq!(rules.base_mobilization_speed, Some(0.01));
    assert_eq!(rules.truck_natural_attrition, Some(0.003));
    assert_eq!(rules.truck_natural_attrition_factor, Some(0.65));
}

#[test]
fn mobilization_current_header_reader_rejects_overcapacity_budget_targets_rates_and_nonzero_uninitialized_clock() {
    let (mut w, s) = fixture();
    add_direct_state_recruitment(&mut w, s, 0.25).unwrap();
    elapse(&mut w, 1);
    let valid = full(&w);
    let body = postcard::to_stdvec(&w.state_grid.state_recruitment).unwrap();
    let mut needle = (body.len() as u64).to_le_bytes().to_vec();
    needle.extend_from_slice(&body);
    let offsets = valid.windows(needle.len()).enumerate().filter_map(|(i, b)| (b == needle.as_slice()).then_some(i)).collect::<Vec<_>>();
    assert_eq!(offsets.len(), 1);
    for case in 0..9 {
        let mut bad = w.state_grid.state_recruitment.clone();
        let book = &mut bad[s];
        match case {
            0 => book.budget_micro = u64::MAX,
            1 => book.spent_micro = u64::MAX,
            2 => book.pending_target_micro = u64::MAX,
            3 => book.eligible_target_micro = u64::MAX,
            4 => book.rate_micro_per_day = f64::MAX,
            5 => book.mobilization_day = None,
            6 => book.budget_fraction = 1.0,
            7 => book.mobilization_day = Some(w.day + 1),
            _ => book.mobilization_holder = w.st.n_countries as u16,
        }
        let payload = postcard::to_stdvec(&bad).unwrap();
        let mut replacement = (payload.len() as u64).to_le_bytes().to_vec();
        replacement.extend_from_slice(&payload);
        let mut bytes = valid.clone();
        bytes.splice(offsets[0]..offsets[0] + needle.len(), replacement);
        let mut loaded = w.clone();
        assert!(
            aoww_core::testkit::load_complete(&mut loaded, bytes).is_err(),
            "case {case}: current Header reader must reject malformed day-book"
        );
        assert_eq!(full(&loaded), valid, "failed complete load does not half-commit claims or pool");
    }
}

#[test]
fn empty_physical_population_needs_no_invented_base_but_first_positive_work_refuses_missing_define() {
    let mut data = aoww_core::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 0);
    for state in &mut data.states {
        state.manpower = 0;
    }
    data.defines.base_mobilization_speed = None;
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(6, 3, 0)), &data, WarMode::None, 1.0);
    state_recruitment_inputs_checked(&w).unwrap();
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert!(w.state_grid.state_recruitment.iter().all(|b| b.pending_target_micro == 0 && b.rate_micro_per_day == 0.0));
    let before = (w.pools.manpower.clone(), w.countries.trickle_carry.clone(), w.state_grid.state_recruitment.clone());
    Arc::make_mut(&mut w.st).states[0].manpower = 1_000_000;
    assert!(aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap_err().contains("BASE_MOBILIZATION_SPEED"));
    assert_eq!((w.pools.manpower.clone(), w.countries.trickle_carry.clone(), w.state_grid.state_recruitment.clone()), before);
}

#[test]
fn rejected_and_identical_commands_preserve_stale_daily_books_and_complete_header() {
    let (mut w, _) = fixture();
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    let same = Command::Country(aoww_core::sim::CountryCommand::Conscription { owner: CountryId(0), law: w.pools.conscription_law[0] });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&same)); // Settle existing unrelated order projections.
    w.day += 3;
    w.alive[1] = false;
    w.politics.political_power[0] = 0;
    let books = w.state_grid.state_recruitment.clone();
    let before = full(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    for command in
        [same, Command::Country(aoww_core::sim::CountryCommand::Conscription { owner: CountryId(0), law: ConscriptionLaw::VolunteerOnly })]
    {
        let outcome = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
        assert_eq!(outcome.rejected.len(), 1);
        assert_eq!(outcome.rejected[0].0, 0);
        assert_eq!(w.state_grid.state_recruitment, books);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
        assert_eq!(full(&w), before);
    }
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert!(
        w.state_grid.state_recruitment.iter().any(|b| b.mobilization_day == Some(w.day)),
        "actual scheduler still advances the saved day clock"
    );
}

#[test]
fn successful_idea_source_snapshots_future_rate_without_backdating_elapsed_budget() {
    let (mut w, s) = fixture();
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s, CountryId(0), true);
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "daily_rate_source".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([("mobilization_speed".into(), 0.5)]),
            ..Default::default()
        },
    );
    let old = w.state_grid.state_recruitment[s].rate_micro_per_day;
    let before = pool(&w, 0);
    w.day += 1;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_ideas = daily_rate_source"), 0);
    assert!(w.politics.ideas[0].iter().any(|id| id == "daily_rate_source"));
    assert_eq!(pool(&w, 0) - before, old.floor() as i128, "new source cannot rewrite elapsed old-rate work");
    assert!((w.state_grid.state_recruitment[s].rate_micro_per_day - old * 1.5).abs() < 1e-5);
    let before = pool(&w, 0);
    w.day += 1;
    aoww_core::testkit::scenarios::reconcile_state_recruitment(&mut w).unwrap();
    assert_eq!(pool(&w, 0) - before, (old * 1.5).floor() as i128);
}

#[test]
fn actual_manpower_return_funds_previously_unfunded_cohort_refund_without_changing_quota() {
    let (mut w, s) = fixture();
    aoww_core::testkit::diplomacy::set_state_core(&mut w, s, CountryId(0), true);
    initialize_state_recruitment(&mut w);
    w.pools.manpower[0] = 0;
    w.countries.trickle_carry[0] = 0;
    assert!(set_conscription_law(&mut w, CountryId(0), ConscriptionLaw::DisarmedNation));
    let quota = recruitment_sources(&w);
    let claim = target(&w, s, 0).own_mobilized_micro;
    assert!(claim > 0, "spent cohort cannot be refunded from an empty reserve");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("add_manpower = 10"), 0);
    assert_eq!(recruitment_sources(&w), quota);
    assert_eq!(pool(&w, 0), 0, "real returned reserve funds the old obligation before becoming spendable");
    assert_eq!(target(&w, s, 0).own_mobilized_micro, claim - 10_000_000);
}
