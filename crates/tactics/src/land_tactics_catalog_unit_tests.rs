use super::*;

const FIXTURE: &str = r#"
phases = {
    close_combat
    street_fighting
}

tactic_basic_attack = {
    is_attacker = yes
    trigger = {
        is_attacker = yes
        phase = no
    }
    active = yes
    base = { factor = 4 }
    picture = attack
    countered_by = tactic_counterattack
    attacker = 0.05
}

tactic_counterattack = {
    is_attacker = no
    trigger = {
        is_attacker = no
        skill_advantage > 0
        phase = no
    }
    active = yes
    base = {
        factor = 4
        modifier = {
            add = 4
            has_trait = unyielding_defender
        }
    }
    defender = 0.25
}

tactic_assault = {
    is_attacker = yes
    trigger = {
        is_attacker = yes
        phase = no
        has_artillery_ratio > 0.1
    }
    active = yes
    base = {
        factor = 2
        modifier = {
            add = 2
            has_trait = aggressive_assaulter
        }
        modifier = {
            factor = 0.2
            NOT = { is_fighting_in_terrain = urban }
        }
    }
    countered_by = tactic_counterattack
    phase = close_combat
    attacker = 0.25
}

tactic_cc_withdraw = {
    is_attacker = yes
    trigger = { is_attacker = yes  phase = close_combat }
    active = yes
    base = { factor = 1 }
    display_phase = close_combat
    phase = no
    attacker = -0.05
    defender = -0.05
}

tactic_sb_hold = {
    is_attacker = yes
    trigger = { is_attacker = yes  phase = seize_bridge }
    base = { factor = 4 }
    display_phase = seize_bridge
    combat_width = -0.25
    attacker = 0.2
}

tactic_grand_banzai = {
    only_show_for = JAP
    is_attacker = yes
    trigger = { tag = JAP  is_attacker = yes  phase = no }
    active = no
    countered_by = tactic_overwhelming_fire
    base = { factor = 4 }
    attacker = 0.3
    defender = 0.1
}

tactic_sf_armor = {
    is_attacker = yes
    trigger = {
        is_attacker = yes
        phase = street_fighting
        custom_trigger_tooltip = {
            tooltip = has_flame_tank_units
            OR = {
                has_unit_type = light_flame_tank
                has_unit_type = medium_flame_tank
            }
        }
    }
    active = yes
    display_phase = street_fighting
    base = { factor = 2 }
    attacker = 0.15
    combat_width = -0.1
    defender_org_damage_modifier = -0.1
}

tactic_broken = {
    is_attacker = yes
    trigger = { is_attacker = yes  phase = no  secret_sauce = yes }
    base = { factor = 3 }
    attacker = 0.1
}

tactic_notfinite = {
    is_attacker = no
    trigger = { is_attacker = no  phase = no }
    base = { factor = inf }
    defender = 0.1
}

tactic_noside = {
    trigger = { phase = no }
    base = { factor = 1 }
}

not_a_tactic = { something = 1 }
"#;

fn fixture() -> TacticCatalog {
    TacticCatalog::parse(FIXTURE)
}

#[test]
fn parses_phases_and_tactic_ids() {
    let cat = fixture();
    assert_eq!(cat.phases, vec!["close_combat".to_string(), "street_fighting".to_string()]);
    assert_eq!(cat.get("tactic_basic_attack").unwrap().id, "tactic_basic_attack");
    assert_eq!(cat.get("tactic_no_such").map(|_| ()), None);
    assert_eq!(cat.unknown_root_keys, vec!["not_a_tactic".to_string()]);
    // tactics sorted by id
    let ids: Vec<&str> = cat.tactics.iter().map(|t| t.id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
}

#[test]
fn parses_sides_active_and_counters() {
    let cat = fixture();
    let a = cat.get("tactic_basic_attack").unwrap();
    assert!(a.is_attacker);
    assert_eq!(a.active, Some(true));
    assert_eq!(a.countered_by, vec!["tactic_counterattack".to_string()]);
    assert_eq!(a.mods.attacker, 0.05);
    assert!(a.line >= 4, "source line should be found, got {}", a.line);
    let d = cat.get("tactic_grand_banzai").unwrap();
    assert_eq!(d.active, Some(false));
    assert_eq!(d.only_show_for.as_deref(), Some("JAP"));
    // `active` omitted entirely (tactic_sb_hold) is distinct from active = no.
    assert_eq!(cat.get("tactic_sb_hold").unwrap().active, None);
}

#[test]
fn distinguishes_explicit_no_from_missing_phase() {
    let cat = fixture();
    // `phase = no` in the definition: an explicit change back to standard.
    assert_eq!(cat.get("tactic_cc_withdraw").unwrap().phase, Some(PhaseChange::Standard));
    // Missing `phase`: no phase change at all.
    assert_eq!(cat.get("tactic_sb_hold").unwrap().phase, None);
    // A named phase change.
    assert_eq!(cat.get("tactic_assault").unwrap().phase, Some(PhaseChange::Named("close_combat".into())));
    // In triggers: `phase = no` is a Standard requirement...
    let t = cat.get("tactic_basic_attack").unwrap();
    assert!(matches!(&t.trigger, Trigger::All(v) if v.iter().any(|x| matches!(x, Trigger::Phase(PhaseReq::Standard)))));
    // ...while `phase = close_combat` is a named one.
    let t = cat.get("tactic_cc_withdraw").unwrap();
    assert!(
        matches!(&t.trigger, Trigger::All(v) if v.iter().any(|x| matches!(x, Trigger::Phase(PhaseReq::Named(n)) if n == "close_combat")))
    );
}

#[test]
fn parses_weight_steps_in_file_order() {
    let cat = fixture();
    let a = cat.get("tactic_assault").unwrap();
    assert_eq!(a.weight.len(), 3);
    assert_eq!(a.weight[0].op, WeightOp::Factor(2.0));
    assert_eq!(a.weight[0].cond, Trigger::All(Vec::new()));
    assert_eq!(a.weight[1].op, WeightOp::Add(2.0));
    assert!(
        matches!(&a.weight[1].cond, Trigger::All(v) if matches!(v.as_slice(), [Trigger::HasTrait(tr)] if tr == "aggressive_assaulter"))
    );
    assert_eq!(a.weight[2].op, WeightOp::Factor(0.2));
    assert!(matches!(&a.weight[2].cond, Trigger::All(v) if matches!(v.as_slice(), [Trigger::Not(inner)]
            if matches!(**inner, Trigger::All(ref w) if matches!(w.as_slice(), [Trigger::FightingInTerrain(t)] if t == "urban")))));
}

#[test]
fn parses_trigger_operators_and_wrappers() {
    let cat = fixture();
    let t = cat.get("tactic_counterattack").unwrap();
    assert!(matches!(&t.trigger, Trigger::All(v) if v.iter().any(|x| matches!(x, Trigger::SkillAdvantage(Cmp::Gt, n) if *n == 0.0))));
    let sf = cat.get("tactic_sf_armor").unwrap();
    let Trigger::All(v) = &sf.trigger else { panic!() };
    // custom_trigger_tooltip wraps an OR of has_unit_type checks.
    assert!(v.iter().any(|x| matches!(x, Trigger::CustomTooltip(inner)
            if matches!(**inner, Trigger::All(ref w) if matches!(w.as_slice(), [Trigger::Any(any)] if any.len() == 2)))));
    assert_eq!(sf.mods.combat_width, -0.1);
    assert_eq!(sf.mods.defender_org_damage_modifier, -0.1);
}

#[test]
fn unknown_trigger_keys_are_recorded_not_dropped() {
    let cat = fixture();
    let t = cat.get("tactic_broken").expect("unknown keys must not drop the tactic");
    let mut unknowns = Vec::new();
    t.trigger.collect_unknown(&mut unknowns);
    assert_eq!(unknowns, vec!["secret_sauce"]);
    assert!(cat.diagnostics.iter().any(|d| d.message.contains("tactic_broken: unknown trigger key secret_sauce")));
}

#[test]
fn non_finite_and_missing_fields_mark_tactic_invalid() {
    let cat = fixture();
    assert!(!cat.get("tactic_notfinite").unwrap().valid);
    assert!(cat.diagnostics.iter().any(|d| d.message.contains("tactic_notfinite: non-finite weight")));
    assert!(!cat.get("tactic_noside").unwrap().valid);
    assert!(cat.diagnostics.iter().any(|d| d.message.contains("tactic_noside: missing is_attacker")));
}

#[test]
fn owner_scope_wrappers_parse() {
    let src = r#"
tactic_blitz = {
    is_attacker = yes
    trigger = {
        is_attacker = yes
        phase = no
        OWNER = { NOT = { has_tactic = tactic_masterful_blitz } }
    }
    base = { factor = 4 }
}
"#;
    let cat = TacticCatalog::parse(src);
    let t = cat.get("tactic_blitz").unwrap();
    let Trigger::All(v) = &t.trigger else { panic!() };
    assert!(v.iter().any(|x| matches!(x, Trigger::OwnerScope(inner)
            if matches!(**inner, Trigger::All(ref w) if matches!(w.as_slice(), [Trigger::Not(n)]
                if matches!(**n, Trigger::All(ref w2) if matches!(w2.as_slice(), [Trigger::HasTactic(id)] if id == "tactic_masterful_blitz")))))));
    // The wrapper must not leak an unknown key.
    let mut unknowns = Vec::new();
    t.trigger.collect_unknown(&mut unknowns);
    assert!(unknowns.is_empty());
}

#[test]
fn unknown_numeric_modifiers_are_kept_as_diagnostics() {
    let src = r#"
tactic_x = {
    is_attacker = yes
    trigger = { is_attacker = yes  phase = no }
    base = { factor = 1 }
    attacker = 0.1
    morale_boost = 0.5
}
"#;
    let cat = TacticCatalog::parse(src);
    let t = cat.get("tactic_x").unwrap();
    assert_eq!(t.unknown_keys, vec!["morale_boost".to_string()]);
    assert_eq!(t.mods.other, vec![("morale_boost".to_string(), 0.5)]);
    assert_eq!(t.mods.attacker, 0.1);
}

#[test]
fn broken_references_and_unknown_phases_are_diagnostics() {
    let src = r#"
tactic_a = {
    is_attacker = yes
    trigger = { is_attacker = yes  phase = no }
    base = { factor = 1 }
    countered_by = tactic_missing
    phase = not_a_phase
    display_phase = also_bad
}
"#;
    let cat = TacticCatalog::parse(src);
    for want in ["countered_by tactic_missing", "phase not_a_phase", "display_phase also_bad"] {
        assert!(cat.diagnostics.iter().any(|d| d.message.contains(want)), "missing {want} in {:?}", cat.diagnostics);
    }
}

#[test]
fn duplicate_ids_keep_the_first_entry() {
    let src = r#"
tactic_dup = {
    is_attacker = yes
    trigger = { is_attacker = yes  phase = no }
    base = { factor = 1 }
    attacker = 0.1
}
tactic_dup = {
    is_attacker = no
    trigger = { is_attacker = no  phase = no }
    base = { factor = 2 }
}
"#;
    let cat = TacticCatalog::parse(src);
    assert_eq!(cat.tactics.len(), 1);
    assert!(cat.get("tactic_dup").unwrap().is_attacker);
    assert!(cat.diagnostics.iter().any(|d| d.message.contains("duplicate tactic tactic_dup")));
}

// ---- real-data tests: they must fail (not skip) when game-data is absent.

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
fn real_file_parses_with_expected_structure() {
    let dir = game_dir();
    let cat = TacticCatalog::load_file(&dir).expect("combat_tactics.txt must parse");
    // The file's phase list, verbatim.
    assert_eq!(
        cat.phases,
        ["close_combat", "tactical_withdrawal", "seize_bridge", "hold_bridge", "street_fighting"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    );
    // Work-order ids plus the close-combat chain.
    for id in ["tactic_basic_attack", "tactic_basic_defend", "tactic_counterattack", "tactic_assault", "tactic_cc_attack"] {
        assert!(cat.get(id).is_some(), "missing {id}");
    }
    assert!(cat.tactics.len() >= 40, "expected the full vanilla set, got {}", cat.tactics.len());
    // Nothing in the vanilla file may fall through our key set silently.
    assert!(cat.unknown_root_keys.is_empty(), "{:?}", cat.unknown_root_keys);
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    // Every tactic is valid and has a trigger with an explicit phase.
    for t in &cat.tactics {
        assert!(t.valid, "{} invalid", t.id);
        assert!(t.unknown_keys.is_empty(), "{} unknown keys {:?}", t.id, t.unknown_keys);
        let mut unknowns = Vec::new();
        t.trigger.collect_unknown(&mut unknowns);
        assert!(unknowns.is_empty(), "{} unknown trigger keys {unknowns:?}", t.id);
        let Trigger::All(v) = &t.trigger else { panic!() };
        assert!(v.iter().any(|x| matches!(x, Trigger::Phase(_))), "{} has no phase requirement", t.id);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_file_basic_attack_and_counterattack_match_the_data() {
    let cat = TacticCatalog::load_file(&game_dir()).unwrap();
    let a = cat.get("tactic_basic_attack").unwrap();
    assert!(a.is_attacker);
    assert_eq!(a.active, Some(true));
    assert_eq!(a.countered_by, vec!["tactic_counterattack".to_string()]);
    assert_eq!(a.mods.attacker, 0.05);
    assert_eq!(a.weight, vec![WeightStep { op: WeightOp::Factor(4.0), cond: Trigger::All(Vec::new()) }]);
    let c = cat.get("tactic_counterattack").unwrap();
    assert!(!c.is_attacker);
    assert_eq!(c.mods.defender, 0.25);
    assert_eq!(c.weight.len(), 2);
    assert_eq!(c.weight[1].op, WeightOp::Add(4.0));
    assert!(matches!(&c.weight[1].cond, Trigger::All(v) if matches!(v.as_slice(), [Trigger::HasTrait(tr)] if tr == "unyielding_defender")));
    // Assault: the special-phase chain entry point.
    let s = cat.get("tactic_assault").unwrap();
    assert_eq!(s.phase, Some(PhaseChange::Named("close_combat".into())));
    assert!((s.mods.attacker - 0.25).abs() < 1e-9);
    // A phase sub-tactic with no `active` key and no phase change.
    let h = cat.get("tactic_attacker_sb_hold").unwrap();
    assert_eq!(h.active, None);
    assert_eq!(h.phase, None);
    assert_eq!(h.display_phase.as_deref(), Some("seize_bridge"));
    // only_show_for / active = no (the improved banzai is Japan-only).
    let g = cat.get("tactic_grand_banzai_charge").unwrap();
    assert_eq!(g.only_show_for.as_deref(), Some("JAP"));
    assert_eq!(g.active, Some(false));
    let m = cat.get("tactic_masterful_blitz").unwrap();
    assert_eq!(m.only_show_for.as_deref(), Some("SOV"));
    assert_eq!(m.active, Some(false));
}
