use super::*;

// A controlled catalog: standard-phase pair with a counter relation, a
// trait-boosted counterattack, an assault-like phase starter, close-combat
// followers, and a zero-weight tactic.
const CATALOG: &str = r#"
phases = { close_combat }

tactic_basic_attack = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no }
active = yes
base = { factor = 4 }
countered_by = tactic_counterattack
attacker = 0.05
}

tactic_assault = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no  has_artillery_ratio > 0.1 }
active = yes
base = {
    factor = 2
    modifier = { add = 2  has_trait = aggressive_assaulter }
    modifier = { factor = 0.2  NOT = { is_fighting_in_terrain = urban } }
}
countered_by = tactic_counterattack
phase = close_combat
attacker = 0.25
}

tactic_shock = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no }
active = yes
base = { factor = 4 }
countered_by = tactic_ambush
defender = -0.25
}

tactic_encirclement = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no  frontage_full = yes  has_reserves = yes }
active = yes
base = { factor = 4 }
combat_width = 0.5
attacker = 0.25
defender = 0.05
}

tactic_zero_weight = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no }
active = yes
base = { factor = 0 }
attacker = 1.0
}

tactic_locked = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no }
active = no
base = { factor = 100 }
attacker = 0.5
}

tactic_basic_defend = {
is_attacker = no
trigger = { is_attacker = no  phase = no }
active = yes
base = { factor = 4 }
defender = 0.05
}

tactic_counterattack = {
is_attacker = no
trigger = { is_attacker = no  skill_advantage > 0  phase = no }
active = yes
base = {
    factor = 4
    modifier = { add = 4  has_trait = unyielding_defender }
}
defender = 0.25
}

tactic_ambush = {
is_attacker = no
trigger = { is_attacker = no  phase = no  OR = { skill_advantage > 1  skill > 2  has_trait = trickster } }
active = yes
base = { factor = 4 }
countered_by = tactic_breakthrough
attacker = -0.25
}

tactic_breakthrough = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no  hardness > 0.5 }
active = yes
base = { factor = 4 }
countered_by = tactic_backhand_blow
attacker = 0.25
defender = -0.15
}

tactic_cc_attack = {
is_attacker = yes
trigger = { is_attacker = yes  phase = close_combat }
active = yes
base = { factor = 4 }
display_phase = close_combat
attacker = 0.1
defender = 0.05
}

tactic_cc_defend = {
is_attacker = no
trigger = { is_attacker = no  phase = close_combat }
active = yes
base = { factor = 4 }
display_phase = close_combat
defender = 0.1
}

tactic_cc_exit = {
is_attacker = no
trigger = { is_attacker = no  phase = close_combat }
active = yes
base = { factor = 4 }
phase = no
defender = 0.1
}
"#;

/// Assault-dominant mini catalog for the phase-entry test: the only
/// standard-phase attacker tactic is assault (needs artillery), and it
/// starts close_combat.
const ASSAULT_CATALOG: &str = r#"
phases = { close_combat }

tactic_assault = {
is_attacker = yes
trigger = { is_attacker = yes  phase = no  has_artillery_ratio > 0.1 }
active = yes
base = { factor = 100 }
countered_by = tactic_counterattack
phase = close_combat
attacker = 0.25
}

tactic_cc_attack = {
is_attacker = yes
trigger = { is_attacker = yes  phase = close_combat }
active = yes
base = { factor = 4 }
attacker = 0.1
defender = 0.05
}

tactic_basic_defend = {
is_attacker = no
trigger = { is_attacker = no  phase = no }
active = yes
base = { factor = 4 }
defender = 0.05
}

tactic_cc_defend = {
is_attacker = no
trigger = { is_attacker = no  phase = close_combat }
active = yes
base = { factor = 4 }
defender = 0.1
}

tactic_counterattack = {
is_attacker = no
trigger = { is_attacker = no  skill_advantage > 0  phase = no }
active = yes
base = { factor = 4 }
defender = 0.25
}
"#;

fn catalog() -> TacticCatalog {
    TacticCatalog::parse(CATALOG)
}

fn no_unlocks(_: &str) -> Ternary {
    Ternary::False
}

fn always_unlocked(_: &str) -> Ternary {
    Ternary::True
}

fn unknown_unlocks(_: &str) -> Ternary {
    Ternary::Unknown("no unlock data".into())
}

fn never(_: &str) -> Ternary {
    Ternary::False
}

/// Attacker GER (skill 3) vs defender POL (skill 4), plains, standard
/// phase, no traits, no unlocks, no recon.
fn side_ctx_pair(att_skill: f64, def_skill: f64) -> BattleContext<'static> {
    BattleContext {
        battle_key: 1234,
        hour: 0,
        phase: PhaseName::Standard,
        terrain: "plains",
        province_vp: 0.0,
        has_combat_modifier: &never,
        attacker: SideContext {
            country: 1,
            tag: "GER",
            is_attacker: true,
            commander_skill: att_skill,
            commander_traits: &[],
            recon_advantage: false,
            hardness: 0.0,
            artillery_ratio: 0.0,
            has_reserves: false,
            frontage_full: false,
            preferred_tactic: None,
            preferred_tactic_factor: 0.0,
            has_tactic: &no_unlocks,
            has_unit_type: &never,
        },
        defender: SideContext {
            country: 2,
            tag: "POL",
            is_attacker: false,
            commander_skill: def_skill,
            commander_traits: &[],
            recon_advantage: false,
            hardness: 0.0,
            artillery_ratio: 0.0,
            has_reserves: false,
            frontage_full: false,
            preferred_tactic: None,
            preferred_tactic_factor: 0.0,
            has_tactic: &no_unlocks,
            has_unit_type: &never,
        },
    }
}

fn ctx() -> BattleContext<'static> {
    side_ctx_pair(3.0, 4.0)
}

fn state() -> BattleTacticState {
    BattleTacticState { attacker_country: 1, defender_country: 2, ..Default::default() }
}

// ---- weights and eligibility ----

#[test]
fn weight_add_then_factor_follows_file_order() {
    let cat = catalog();
    let mut c = ctx();
    c.attacker.artillery_ratio = 0.5;
    let prev = preview_candidates(&cat, &c, true);
    let w = |prev: &[CandidatePreview], id: &str| prev.iter().find(|p| p.id == id).unwrap().clone();
    // No trait, plains: 2 x 0.2 = 0.4.
    assert!((w(&prev, "tactic_assault").weight - 0.4).abs() < 1e-9, "{:?}", w(&prev, "tactic_assault"));
    // Urban, no trait: 2.
    c.terrain = "urban";
    let prev = preview_candidates(&cat, &c, true);
    assert!((w(&prev, "tactic_assault").weight - 2.0).abs() < 1e-9);
    // Urban with trait: 2 + 2 = 4.
    c.attacker.commander_traits = &["aggressive_assaulter"];
    let prev = preview_candidates(&cat, &c, true);
    assert!((w(&prev, "tactic_assault").weight - 4.0).abs() < 1e-9);
    // Plains with trait: (2 + 2) x 0.2 = 0.8.
    c.terrain = "plains";
    let prev = preview_candidates(&cat, &c, true);
    assert!((w(&prev, "tactic_assault").weight - 0.8).abs() < 1e-9);
}

#[test]
fn counterattack_weight_boosted_by_trait() {
    let cat = catalog();
    let mut c = ctx();
    c.attacker.commander_skill = 3.0; // defender advantage +1 > 0
    let prev = preview_candidates(&cat, &c, false);
    assert!((prev.iter().find(|p| p.id == "tactic_counterattack").unwrap().weight - 4.0).abs() < 1e-9);
    c.defender.commander_traits = &["unyielding_defender"];
    let prev = preview_candidates(&cat, &c, false);
    assert!((prev.iter().find(|p| p.id == "tactic_counterattack").unwrap().weight - 8.0).abs() < 1e-9);
}

#[test]
fn skill_advantage_is_per_side_and_recon_shifts_it() {
    let cat = catalog();
    // attacker skill 5, defender 3: defender advantage -2 -> counterattack out.
    let c = side_ctx_pair(5.0, 3.0);
    let prev = preview_candidates(&cat, &c, false);
    let ca = prev.iter().find(|p| p.id == "tactic_counterattack").unwrap();
    assert!(!ca.eligible);
    assert!(ca.reasons.iter().any(|r| r.contains("trigger not met")), "{:?}", ca.reasons);
    // Give the defender recon: +5 -> advantage +3 -> in.
    let mut c = side_ctx_pair(5.0, 3.0);
    c.defender.recon_advantage = true;
    let prev = preview_candidates(&cat, &c, false);
    assert!(prev.iter().find(|p| p.id == "tactic_counterattack").unwrap().eligible);
    // `skill > 2` uses the raw commander skill, not recon-boosted.
    let mut c = side_ctx_pair(5.0, 1.0);
    c.defender.recon_advantage = true; // eff 6, advantage +5
    let prev = preview_candidates(&cat, &c, false);
    let amb = prev.iter().find(|p| p.id == "tactic_ambush").unwrap();
    assert!(!amb.eligible, "skill 1 must not pass skill > 2 even with recon: {:?}", amb.reasons);
}

#[test]
fn inactive_tactics_need_unlocks_and_unknown_refuses() {
    let cat = catalog();
    let c = ctx(); // attacker view: tactic_locked is active = no
    let prev = preview_candidates(&cat, &c, true);
    let locked = prev.iter().find(|p| p.id == "tactic_locked").unwrap();
    assert!(!locked.eligible);
    assert!(locked.reasons.iter().any(|r| r.contains("not unlocked")), "{:?}", locked.reasons);
    // Unknown unlock data must refuse too, with the reason kept.
    let mut c = ctx();
    c.attacker.has_tactic = &unknown_unlocks;
    let prev = preview_candidates(&cat, &c, true);
    let locked = prev.iter().find(|p| p.id == "tactic_locked").unwrap();
    assert!(!locked.eligible);
    assert!(locked.reasons.iter().any(|r| r.contains("unlock unknown")), "{:?}", locked.reasons);
    // Unlocked: eligible despite active = no.
    let mut c = ctx();
    c.attacker.has_tactic = &always_unlocked;
    let prev = preview_candidates(&cat, &c, true);
    assert!(prev.iter().find(|p| p.id == "tactic_locked").unwrap().eligible);
}

#[test]
fn zero_weight_tactics_are_excluded_with_reason() {
    let cat = catalog();
    let c = ctx();
    let prev = preview_candidates(&cat, &c, true);
    let z = prev.iter().find(|p| p.id == "tactic_zero_weight").unwrap();
    assert!(!z.eligible);
    assert!(z.reasons.iter().any(|r| r.contains("not positive")), "{:?}", z.reasons);
}

#[test]
fn phase_and_side_gating() {
    let cat = catalog();
    // Standard phase: close-combat tactics are out.
    let c = ctx();
    let prev = preview_candidates(&cat, &c, true);
    assert!(!prev.iter().find(|p| p.id == "tactic_cc_attack").unwrap().eligible);
    // In close_combat: basic_attack (phase = no required) is out.
    let mut c = ctx();
    c.phase = PhaseName::Named("close_combat".into());
    let prev = preview_candidates(&cat, &c, true);
    assert!(!prev.iter().find(|p| p.id == "tactic_basic_attack").unwrap().eligible);
    assert!(prev.iter().find(|p| p.id == "tactic_cc_attack").unwrap().eligible);
    // The defender list never shows attacker tactics.
    let prev = preview_candidates(&cat, &c, false);
    let ids: Vec<&str> = prev.iter().map(|p| p.id.as_str()).collect();
    assert!(ids.contains(&"tactic_cc_defend"));
    assert!(!ids.contains(&"tactic_basic_attack"));
    assert!(!ids.contains(&"tactic_shock"));
    assert!(!ids.contains(&"tactic_cc_attack"));
}

// ---- selection ----

#[test]
fn selection_is_deterministic_and_seed_sensitive() {
    let cat = catalog();
    let c = ctx(); // pools: attacker {basic_attack, shock}, defender {basic_defend, counterattack(adv +1), ambush(skill 4 > 2)}
    let mut st = state();
    let out1 = resolve_round(&cat, &mut st, &c);
    for _ in 0..20 {
        let mut st2 = state();
        let out2 = resolve_round(&cat, &mut st2, &c);
        assert_eq!(out1.attacker_tactic, out2.attacker_tactic);
        assert_eq!(out1.defender_tactic, out2.defender_tactic);
    }
    // Different battle identities (seeds) produce both attacker picks:
    // a two-candidate pool with equal weights must not always pick the
    // first sorted id.
    let mut seen = std::collections::BTreeSet::new();
    for key in 0..200u32 {
        let mut c = ctx();
        c.battle_key = key;
        let mut st = state();
        let out = resolve_round(&cat, &mut st, &c);
        seen.insert(out.attacker_tactic.unwrap());
    }
    assert!(seen.len() >= 2, "selection never varied: {seen:?}");
}

#[test]
fn selection_ignores_adapter_input_order() {
    // The pool iterates the catalog (sorted ids); reversing the adapter's
    // trait list cannot change the pick.
    let cat = catalog();
    let mut a = ctx();
    let mut b = ctx();
    a.defender.commander_traits = &["unyielding_defender", "trickster"];
    b.defender.commander_traits = &["trickster", "unyielding_defender"];
    let mut st_a = state();
    let mut st_b = state();
    let oa = resolve_round(&cat, &mut st_a, &a);
    let ob = resolve_round(&cat, &mut st_b, &b);
    assert_eq!(oa.defender_tactic, ob.defender_tactic);
}

#[test]
fn counter_bonus_weights_are_exact() {
    assert!((counter_bonus_multiplier(0.0) - 1.0).abs() < 1e-9);
    assert!((counter_bonus_multiplier(1.0) - 1.35).abs() < 1e-9);
    assert!((counter_bonus_multiplier(2.0) - 1.7).abs() < 1e-9);
    // Negative advantage grants no bonus.
    assert!((counter_bonus_multiplier(-3.0) - 1.0).abs() < 1e-9);
}

#[test]
fn initiative_loser_picks_first_and_winner_gets_the_bonus() {
    let cat = catalog();
    // attacker skill 3, defender skill 5: the defender wins initiative
    // (advantage +2), the attacker picks first, the defender second with
    // the counter weight bonus against the attacker's pick.
    let c = side_ctx_pair(3.0, 5.0);
    // Counterattack's weight when basic_attack was picked first:
    // base 4 x (1 + 0.35 x 2) = 6.8; basic_defend stays 4.
    let (pool, pool_notes) = build_pool(&cat, &c, &c.defender, 2.0, Some("tactic_basic_attack"), true, &c.phase);
    let w = |id: &str| pool.iter().find(|(i, _)| cat.tactics[*i].id == id).map(|(_, w)| *w).unwrap();
    assert!((w("tactic_counterattack") - 4.0 * 1.7).abs() < 1e-9, "{}", pool_notes.join("; "));
    assert!((w("tactic_basic_defend") - 4.0).abs() < 1e-9);
    // Without the enemy pick (first picker) there is no bonus.
    let (pool, _) = build_pool(&cat, &c, &c.defender, 2.0, None, false, &c.phase);
    let w = |id: &str| pool.iter().find(|(i, _)| cat.tactics[*i].id == id).map(|(_, w)| *w).unwrap();
    assert!((w("tactic_counterattack") - 4.0).abs() < 1e-9);
    // Integration: over many battle seeds the counter combination occurs
    // and, when it does, the countered side is exactly the attacker.
    // (shock x ambush also counters; the shock branch asserts it too.)
    let mut basic_hits = 0;
    let mut shock_hits = 0;
    let mut c = c;
    for key in 0..500u32 {
        c.battle_key = key;
        let mut st = state();
        let out = resolve_round(&cat, &mut st, &c);
        match (out.attacker_tactic.as_deref(), out.defender_tactic.as_deref()) {
            (Some("tactic_basic_attack"), Some("tactic_counterattack")) => {
                basic_hits += 1;
                assert!(out.attacker_countered && !out.defender_countered);
            }
            (Some("tactic_shock"), Some("tactic_ambush")) => {
                shock_hits += 1;
                assert!(out.attacker_countered && !out.defender_countered);
            }
            (Some("tactic_basic_attack"), _) => assert!(!out.attacker_countered),
            (Some("tactic_shock"), _) => assert!(!out.attacker_countered),
            _ => {}
        }
    }
    assert!(basic_hits > 0 && shock_hits > 0, "counter combinations missing: basic {basic_hits}, shock {shock_hits}");
}

// ---- counters and modifiers ----

#[test]
fn counter_disables_only_the_countered_side() {
    let cat = catalog();
    // Explicit pairs through pair_outcome (the shared core).
    let (att_countered, def_countered, mods, _notes) = pair_outcome(&cat, "tactic_basic_attack", "tactic_counterattack").unwrap();
    assert!(att_countered && !def_countered);
    assert_eq!(mods.attacker_damage, 0.0, "basic_attack's +0.05 is disabled");
    assert_eq!(mods.defender_damage, 0.25, "counterattack's +0.25 still applies");
    // Direction respected: shock is countered by ambush, not the reverse.
    let (ac, dc, mods, _) = pair_outcome(&cat, "tactic_shock", "tactic_ambush").unwrap();
    assert!(ac && !dc);
    assert_eq!(mods.defender_damage, 0.0, "shock's -0.25 defender damage disabled");
    assert_eq!(mods.attacker_damage, -0.25, "ambush's -0.25 attacker damage applies");
    // No counter: both apply.
    let (ac, dc, mods, _) = pair_outcome(&cat, "tactic_basic_attack", "tactic_basic_defend").unwrap();
    assert!(!ac && !dc);
    assert_eq!(mods.attacker_damage, 0.05);
    assert_eq!(mods.defender_damage, 0.05);
    // Encirclement width bonus reaches the width field.
    let (_, _, mods, _) = pair_outcome(&cat, "tactic_encirclement", "tactic_basic_defend").unwrap();
    assert_eq!(mods.combat_width, 0.5);
    assert_eq!(mods.attacker_damage, 0.25);
    assert_eq!(mods.defender_damage, 0.10);
}

#[test]
fn unknown_ids_are_rejected_in_pair_outcome() {
    let cat = catalog();
    assert!(pair_outcome(&cat, "tactic_nope", "tactic_basic_defend").is_err());
    assert!(pair_outcome(&cat, "tactic_basic_attack", "tactic_nope").is_err());
}

// ---- rounds, phases, state ----

#[test]
fn first_pick_happens_at_battle_start_and_respects_the_schedule() {
    let cat = catalog();
    let mut c = ctx();
    let mut st = state();
    let out = resolve_round(&cat, &mut st, &c);
    assert!(out.picked_this_round);
    assert!(st.attacker_tactic.is_some() && st.defender_tactic.is_some());
    assert_eq!(st.last_pick_hour, 0);
    assert_eq!(st.next_reselect_hour, 12);
    // Hour 6: not due, same tactics, no pick.
    c.hour = 6;
    let out = resolve_round(&cat, &mut st, &c);
    assert!(!out.picked_this_round);
    assert_eq!(st.rounds, 1);
    // Hour 12: due again.
    c.hour = 12;
    let out = resolve_round(&cat, &mut st, &c);
    assert!(out.picked_this_round);
    assert_eq!(st.rounds, 2);
    assert_eq!(st.last_pick_hour, 12);
}

#[test]
fn same_hour_never_re_picks() {
    let cat = catalog();
    let c = ctx();
    let mut st = state();
    let out1 = resolve_round(&cat, &mut st, &c);
    let out2 = resolve_round(&cat, &mut st, &c);
    assert!(out1.picked_this_round);
    assert!(!out2.picked_this_round);
    assert_eq!(out1.attacker_tactic, out2.attacker_tactic);
    assert_eq!(out1.defender_tactic, out2.defender_tactic);
    assert_eq!(st.rounds, 1);
}

#[test]
fn assault_enters_close_combat_and_the_phase_pool_changes() {
    let cat = TacticCatalog::parse(ASSAULT_CATALOG);
    // Attacker skill 5 > defender 3: the attacker wins initiative, and the
    // defender's counterattack (advantage would be -2) stays out of the pool.
    let mut c = side_ctx_pair(5.0, 3.0);
    c.attacker.artillery_ratio = 0.5; // assault's trigger needs it
    let mut st = state();
    st.attacker_country = 1;
    st.defender_country = 2;
    let out = resolve_round(&cat, &mut st, &c);
    assert_eq!(out.attacker_tactic.as_deref(), Some("tactic_assault"));
    assert_eq!(out.defender_tactic.as_deref(), Some("tactic_basic_defend"));
    assert_eq!(out.phase, PhaseName::Named("close_combat".into()));
    assert_eq!(st.phase, PhaseName::Named("close_combat".into()));
    // Round 2 (12h later): the pool is now the close-combat set.
    c.hour = 12;
    let out = resolve_round(&cat, &mut st, &c);
    assert_eq!(out.attacker_tactic.as_deref(), Some("tactic_cc_attack"));
    assert_eq!(out.defender_tactic.as_deref(), Some("tactic_cc_defend"));
    assert_eq!(out.phase, PhaseName::Named("close_combat".into()));
}

#[test]
fn close_combat_exit_returns_to_standard_phase() {
    let cat = catalog();
    let mut c = ctx();
    c.phase = PhaseName::Named("close_combat".into());
    let mut st = state();
    st.phase = PhaseName::Named("close_combat".into());
    let out = resolve_round(&cat, &mut st, &c);
    // The defender's pool here: cc_defend (stays) and cc_exit (phase = no).
    // Whichever wins, the state must stay consistent; force the exit by
    // checking that a phase = no pick returns to standard via pair core:
    assert!(matches!(out.defender_tactic.as_deref(), Some("tactic_cc_defend") | Some("tactic_cc_exit")));
    if out.defender_tactic.as_deref() == Some("tactic_cc_exit") {
        assert_eq!(out.phase, PhaseName::Standard);
    } else {
        assert_eq!(out.phase, PhaseName::Named("close_combat".into()));
    }
}

#[test]
fn exit_tactic_deterministically_returns_to_standard() {
    // A defender pool that only contains the phase = no exit.
    let mini = TacticCatalog::parse(
        "phases = { close_combat }\n\
         tactic_cc_attack = { is_attacker = yes  trigger = { is_attacker = yes  phase = close_combat }  active = yes  base = { factor = 4 }  attacker = 0.1 }\n\
         tactic_cc_exit = { is_attacker = no  trigger = { is_attacker = no  phase = close_combat }  active = yes  base = { factor = 4 }  phase = no  defender = 0.1 }\n",
    );
    let mut c = ctx();
    c.phase = PhaseName::Named("close_combat".into());
    let mut st = state();
    st.phase = PhaseName::Named("close_combat".into());
    let out = resolve_round(&mini, &mut st, &c);
    assert_eq!(out.defender_tactic.as_deref(), Some("tactic_cc_exit"));
    assert_eq!(out.phase, PhaseName::Standard, "phase = no from the defender's pick returns to standard");
}

#[test]
fn countered_phase_change_is_disabled() {
    // assault (phase -> close_combat) is countered by counterattack.
    let mini = TacticCatalog::parse(
        "phases = { close_combat }\n\
         tactic_assault = { is_attacker = yes  trigger = { is_attacker = yes  phase = no }  active = yes  base = { factor = 100 }  countered_by = tactic_counterattack  phase = close_combat  attacker = 0.25 }\n\
         tactic_counterattack = { is_attacker = no  trigger = { is_attacker = no  phase = no }  active = yes  base = { factor = 100 }  defender = 0.25 }\n",
    );
    let c = ctx();
    let mut st = state();
    let out = resolve_round(&mini, &mut st, &c);
    assert_eq!(out.attacker_tactic.as_deref(), Some("tactic_assault"));
    assert_eq!(out.defender_tactic.as_deref(), Some("tactic_counterattack"));
    assert!(out.attacker_countered);
    assert_eq!(out.phase, PhaseName::Standard, "a countered tactic's phase change is disabled too");
    assert_eq!(out.modifiers.attacker_damage, 0.0);
    assert_eq!(out.modifiers.defender_damage, 0.25);
}

#[test]
fn state_resets_when_the_engagement_changes_sides() {
    let cat = catalog();
    let mut c = ctx();
    c.battle_key = 42;
    let mut store = TacticStateStore::new();
    let st = store.ensure(42, 1, 2);
    resolve_round(&cat, st, &c);
    assert!(store.get(42).unwrap().attacker_tactic.is_some());
    // Attacker changes: reset (fresh eligibility, standard phase).
    let st2 = store.ensure(42, 9, 2);
    assert_eq!(st2.attacker_country, 9);
    assert_eq!(st2.attacker_tactic, None);
    assert_eq!(st2.rounds, 0);
    assert_eq!(st2.phase, PhaseName::Standard);
}

#[test]
fn end_battle_clears_and_new_battles_do_not_inherit() {
    let cat = catalog();
    let mut c = ctx();
    c.battle_key = 7;
    let mut store = TacticStateStore::new();
    let st = store.ensure(7, 1, 2);
    let out = resolve_round(&cat, st, &c);
    assert!(out.picked_this_round);
    assert_eq!(store.len(), 1);
    store.end_battle(7);
    assert!(store.is_empty());
    // A later fight at the same province starts from scratch.
    let fresh = store.ensure(7, 1, 2);
    assert_eq!(fresh.rounds, 0);
    assert_eq!(fresh.attacker_tactic, None);
    assert_eq!(fresh.phase, PhaseName::Standard);
}

#[test]
fn empty_pool_picks_nothing_and_the_battle_continues() {
    let mini = TacticCatalog::parse(
        "phases = { close_combat }\n\
         tactic_cc_attack = { is_attacker = yes  trigger = { is_attacker = yes  phase = close_combat }  active = yes  base = { factor = 4 }  attacker = 0.1 }\n",
    );
    let mut c = ctx();
    let mut st = state();
    st.phase = PhaseName::Named("close_combat".into());
    let out = resolve_round(&mini, &mut st, &c);
    assert_eq!(out.attacker_tactic.as_deref(), Some("tactic_cc_attack"));
    assert_eq!(out.defender_tactic, None);
    assert!(out.notes.iter().any(|n| n.contains("no eligible tactic")), "{:?}", out.notes);
    assert_eq!(out.modifiers.attacker_damage, 0.1);
    // The empty side keeps re-rolling on schedule; state stays consistent.
    assert_eq!(st.rounds, 1);
    c.hour = 12;
    let out = resolve_round(&mini, &mut st, &c);
    assert!(out.picked_this_round);
    assert_eq!(out.defender_tactic, None);
}

// ---- preview ----

#[test]
fn preview_is_read_only_and_reasoned() {
    let cat = catalog();
    let mut c = ctx();
    c.attacker.has_tactic = &unknown_unlocks;
    let prev1 = preview_candidates(&cat, &c, true);
    let prev2 = preview_candidates(&cat, &c, true);
    assert_eq!(prev1, prev2);
    let locked = prev1.iter().find(|p| p.id == "tactic_locked").unwrap();
    assert!(!locked.eligible && !locked.reasons.is_empty());
    // The unknown unlock was never granted.
    assert!(prev1.iter().all(|p| p.id != "tactic_locked" || !p.eligible));
}

// ---- snapshot / restore ----

#[test]
fn snapshot_round_trip_preserves_state() {
    let cat = catalog();
    let mut c = ctx();
    let mut store = TacticStateStore::new();
    for (prov, att, def) in [(10u32, 1u16, 2u16), (20, 3, 4)] {
        c.battle_key = prov;
        let st = store.ensure(prov, att, def);
        resolve_round(&cat, st, &c);
    }
    // Put one battle into a special phase to exercise phase persistence.
    store.ensure(20, 3, 4).phase = PhaseName::Named("close_combat".into());
    let snaps = store.snapshot();
    assert_eq!(snaps.len(), 2);
    // BTreeMap order: province 10 first.
    assert_eq!(snaps[0].province, 10);
    let restored = TacticStateStore::restore(snaps.clone(), &cat).expect("valid snapshot must restore");
    assert_eq!(restored.snapshot(), snaps);
}

#[test]
fn restore_rejects_corrupt_references_wholesale() {
    let cat = catalog();
    let mut st = state();
    st.attacker_tactic = Some("tactic_basic_attack".into());
    st.defender_tactic = Some("tactic_basic_defend".into());
    st.last_pick_hour = 12;
    st.next_reselect_hour = 24;
    let good = BattleTacticSnapshot { province: 1, state: st.clone() };
    assert!(TacticStateStore::restore(vec![good], &cat).is_ok());

    let mut bad_tactic = st.clone();
    bad_tactic.attacker_tactic = Some("tactic_erased".into());
    let dup = BattleTacticSnapshot { province: 2, state: bad_tactic };
    // The whole batch fails, including the valid first entry.
    let err = TacticStateStore::restore(vec![BattleTacticSnapshot { province: 1, state: st.clone() }, dup], &cat);
    assert!(matches!(err, Err(RestoreError::UnknownTactic { .. })));

    let mut bad_phase = st.clone();
    bad_phase.phase = PhaseName::Named("close_combat_x".into());
    let err = TacticStateStore::restore(vec![BattleTacticSnapshot { province: 1, state: bad_phase }], &cat);
    assert!(matches!(err, Err(RestoreError::UnknownPhase { .. })));

    let mut bad_hours = st.clone();
    bad_hours.next_reselect_hour = 0;
    bad_hours.last_pick_hour = 5;
    let err = TacticStateStore::restore(vec![BattleTacticSnapshot { province: 1, state: bad_hours }], &cat);
    assert!(matches!(err, Err(RestoreError::BadHours { .. })));

    let mut same = st.clone();
    same.defender_country = same.attacker_country;
    let err = TacticStateStore::restore(vec![BattleTacticSnapshot { province: 1, state: same }], &cat);
    assert!(matches!(err, Err(RestoreError::SameCountries { .. })));

    let d1 = BattleTacticSnapshot { province: 3, state: st.clone() };
    let d2 = BattleTacticSnapshot { province: 3, state: st };
    let err = TacticStateStore::restore(vec![d1, d2], &cat);
    assert!(matches!(err, Err(RestoreError::DuplicateProvince { province: 3 })));
}

#[test]
fn new_tactic_store_has_no_fabricated_history() {
    // A newly initialized store contains no battles or historical picks.
    let store = TacticStateStore::new();
    assert!(store.is_empty());
    assert_eq!(store.snapshot(), Vec::new());
}

// ---- real data ----

fn game_dir() -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(std::env::var_os("AOWW_DATA_DIR").unwrap_or_else(|| "game-data".into()));
    assert!(
        dir.join("map/definition.csv").exists(),
        "game-data not found at {} (set AOWW_DATA_DIR); real-data tests must not be skipped",
        dir.display()
    );
    dir
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_data_germany_attacks_poland_deterministically() {
    let cat = TacticCatalog::load_file(&game_dir()).unwrap();
    let mut c = ctx();
    // Doctrine unlocks: neither side researched any (has_tactic false).
    let mut attacker_picks = std::collections::BTreeSet::new();
    let mut defender_picks = std::collections::BTreeSet::new();
    for key in 0..300u32 {
        c.battle_key = key;
        let mut st = state();
        for hour in [0u64, 12, 24, 36] {
            c.hour = hour;
            let out = resolve_round(&cat, &mut st, &c);
            assert!(out.picked_this_round, "every visited hour is on the reselect schedule");
            attacker_picks.insert(out.attacker_tactic.expect("vanilla standard pools are never empty"));
            defender_picks.insert(out.defender_tactic.expect("vanilla standard pools are never empty"));
            assert_eq!(out.phase, PhaseName::Standard, "no phase-changing tactic is eligible here");
        }
    }
    // Eligible pools with these skills (attacker 3 vs defender 4, no
    // reserves/frontage, no artillery, no unlocks):
    // attacker: basic_attack, shock;
    // defender: basic_defend, counterattack (advantage +1), ambush (skill 4 > 2).
    for id in &attacker_picks {
        assert!(["tactic_basic_attack", "tactic_shock"].contains(&id.as_str()), "unexpected attacker pick {id}");
    }
    for id in &defender_picks {
        assert!(["tactic_basic_defend", "tactic_counterattack", "tactic_ambush"].contains(&id.as_str()), "unexpected defender pick {id}");
    }
    assert!(attacker_picks.len() >= 2 || defender_picks.len() >= 2, "seed variety missing");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_data_pair_fixtures_show_damage_width_and_counter_recovery() {
    let cat = TacticCatalog::load_file(&game_dir()).unwrap();
    // Plain pair: vanilla numbers.
    let (ac, dc, mods, _) = pair_outcome(&cat, "tactic_basic_attack", "tactic_basic_defend").unwrap();
    assert!(!ac && !dc);
    assert!((mods.attacker_damage - 0.05).abs() < 1e-6);
    assert!((mods.defender_damage - 0.05).abs() < 1e-6);
    // Countered: the countered tactic's contribution disappears.
    let (ac, _, mods, notes) = pair_outcome(&cat, "tactic_basic_attack", "tactic_counterattack").unwrap();
    assert!(ac);
    assert!(mods.attacker_damage.abs() < 1e-6, "countered attacker damage must return to baseline");
    assert!((mods.defender_damage - 0.25).abs() < 1e-6);
    assert!(notes.iter().any(|n| n.contains("countered")), "{notes:?}");
    // Encirclement: width +0.5, attacker +0.25, defender +0.05.
    let (_, _, mods, _) = pair_outcome(&cat, "tactic_encirclement", "tactic_basic_defend").unwrap();
    assert!((mods.combat_width - 0.5).abs() < 1e-6);
    assert!((mods.attacker_damage - 0.25).abs() < 1e-6);
    assert!((mods.defender_damage - 0.10).abs() < 1e-6);
    // Urban defense chain: org damage modifiers sum through.
    let (_, _, mods, _) = pair_outcome(&cat, "tactic_sf_storm", "tactic_urban_defense").unwrap();
    assert!((mods.attacker_damage - 0.0).abs() < 1e-6, "{mods:?}");
    assert!((mods.defender_damage - 0.15).abs() < 1e-6, "{mods:?}");
    assert!((mods.attacker_org_damage - (-0.1)).abs() < 1e-6, "{mods:?}");
    assert!((mods.defender_org_damage - (-0.05)).abs() < 1e-6, "{mods:?}");
}
