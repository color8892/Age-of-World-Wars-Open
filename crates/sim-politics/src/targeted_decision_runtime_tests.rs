//! Runtime regression tests shared by Cargo and the standalone harness.

use crate::targeted_decision_candidates::{CandidateContext, NamedArrayIds, ResolutionStatus, TargetId};
use crate::targeted_decision_runtime::*;
use aoww_data::targeted_decision_data::{DecisionCost, TargetedDecisionData};
use aoww_script::{Op, Script, ScriptValue};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const REPORT_DIR: &str = "target/verification/targeted-decision-runtime";

// ------------------------------------------------------------------
// The adapter double: a deterministic mini-world.
// ------------------------------------------------------------------

/// Evaluation scope inside the double (states by vanilla id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mini {
    Country(u16),
    State(u32),
}

struct TestState {
    owner: u16,
    controller: u16,
    continent: u16,
    /// Countries for which this state is the capital.
    capital_of: BTreeSet<u16>,
}

/// Everything the launch path may touch, for "nothing changed" asserts.
#[derive(Clone, Debug, PartialEq)]
struct WorldSnapshot {
    paid: Vec<(u16, i32)>,
    effects: Vec<(String, u16, TargetScope)>,
    active: Vec<ActiveTargetedDecision>,
    cooldowns: Vec<((u16, String, String), u32)>,
    pp: BTreeMap<u16, i64>,
}

#[derive(Default)]
struct TestWorld {
    day: u32,
    tags: BTreeMap<String, u16>,
    alive: BTreeSet<u16>,
    states: BTreeMap<u32, TestState>,
    /// Internal index → vanilla id; the index is the rank in ascending
    /// id order, so `state_index` is a binary search, never arithmetic.
    order: Vec<u32>,
    pp: BTreeMap<u16, i64>,
    /// When false, `can_pay` answers unknown (for Unknown tests).
    pp_known: bool,
    flags: BTreeSet<(u16, String)>,
    /// `(country, character)` pairs answering `has_country_leader`.
    leaders: BTreeSet<(u16, String)>,
    vars: BTreeMap<(u16, String), f64>,
    arrays: BTreeMap<String, NamedArrayIds>,
    /// Per country: the `ROOT.core_states` array contents.
    core_states: BTreeMap<u16, BTreeSet<u32>>,
    dlcs: BTreeSet<String>,
    active: Vec<ActiveTargetedDecision>,
    cooldowns: BTreeMap<(u16, String, String), u32>,
    taken_once: BTreeSet<(u16, String, String, TargetId)>,
    /// Observation log: (paid actor, amount).
    paid_log: Vec<(u16, i32)>,
    /// Observation log: (first effect key, actor, FROM scope).
    effect_log: Vec<(String, u16, TargetScope)>,
    /// First key of every trigger script the runtime evaluated, in
    /// order. Interior-mutable: the view side takes `&self`.
    trigger_calls: std::cell::RefCell<Vec<String>>,
}

fn tag_id(w: &TestWorld, tag: &str) -> u16 {
    *w.tags.get(tag).unwrap_or_else(|| panic!("test world lacks tag {tag}"))
}

fn first_key(script: &Script) -> String {
    script.items.first().and_then(|i| i.key.clone()).unwrap_or_default()
}

impl TestWorld {
    fn new() -> Self {
        let mut w = TestWorld::default();
        for (i, tag) in ["ENG", "FRA", "GER"].iter().enumerate() {
            w.tags.insert(tag.to_string(), i as u16);
            w.alive.insert(i as u16);
            w.pp.insert(i as u16, 200);
        }
        w.pp_known = true;
        w
    }

    /// Adds states with ascending vanilla ids, owned by ENG (id 0).
    fn add_states(&mut self, ids: &[u32]) {
        for &id in ids {
            self.states.insert(id, TestState { owner: 0, controller: 0, continent: 1, capital_of: BTreeSet::new() });
        }
        self.order = self.states.keys().copied().collect();
    }

    fn actor(&self, tag: &str) -> u16 {
        tag_id(self, tag)
    }

    fn fingerprint(&self) -> WorldSnapshot {
        WorldSnapshot {
            paid: self.paid_log.clone(),
            effects: self.effect_log.clone(),
            active: self.active.clone(),
            cooldowns: self.cooldowns.iter().map(|(k, &v)| (k.clone(), v)).collect(),
            pp: self.pp.clone(),
        }
    }
}

impl TargetedRuntimeView for TestWorld {
    fn country_valid(&self, country: aoww_types::CountryId) -> bool {
        self.alive.contains(&country.raw())
    }
    fn day(&self) -> u32 {
        self.day
    }
    fn state_index(&self, vanilla_id: u32) -> Option<usize> {
        self.order.binary_search(&vanilla_id).ok()
    }
    fn state_vanilla_id(&self, index: usize) -> Option<u32> {
        self.order.get(index).copied()
    }
    fn fill_candidate_context(&self, actor: u16, ctx: &mut CandidateContext) {
        ctx.country_ids = self.tags.clone();
        ctx.valid_state_ids = self.order.iter().copied().collect();
        ctx.state_candidates = ctx.valid_state_ids.clone();
        for (name, set) in &self.arrays {
            ctx.named_arrays.insert(name.clone(), set.clone());
        }
        if let Some(set) = self.core_states.get(&actor) {
            ctx.named_arrays.insert("ROOT.core_states".to_string(), NamedArrayIds::State(set.clone()));
        }
        let owned: BTreeSet<u32> = self.states.iter().filter(|(_, s)| s.owner == actor).map(|(&id, _)| id).collect();
        ctx.state_filter_candidates.insert("any_owned_state".to_string(), owned);
        let controlled: BTreeSet<u32> = self.states.iter().filter(|(_, s)| s.controller == actor).map(|(&id, _)| id).collect();
        ctx.state_filter_candidates.insert("any_controlled_state".to_string(), controlled);
        for (&id, s) in &self.states {
            let name = match s.continent {
                1 => "europe",
                5 => "africa",
                6 => "asia",
                _ => continue,
            };
            ctx.state_filter_candidates.entry(name.to_string()).or_default().insert(id);
        }
    }
    fn trigger_actor_scope(&self, script: &Script, actor: u16) -> Option<bool> {
        self.trigger_calls.borrow_mut().push(first_key(script));
        self.eval(script, actor, Mini::Country(actor), Mini::Country(actor))
    }
    fn trigger_target_scope(&self, script: &Script, actor: u16, target: TargetScope) -> Option<bool> {
        self.trigger_calls.borrow_mut().push(first_key(script));
        let from = match target {
            TargetScope::Country(c) => Mini::Country(c),
            TargetScope::State(i) => Mini::State(self.state_vanilla_id(i).unwrap_or(u32::MAX)),
        };
        self.eval(script, actor, Mini::Country(actor), from)
    }
    fn country_number_value(&self, value: &ScriptValue, actor: u16) -> Option<f64> {
        let name = value.as_str()?;
        self.vars.get(&(actor, name.to_string())).copied()
    }
    fn country_number_script(&self, script: &Script, _actor: u16) -> Option<f64> {
        // The double resolves a dynamic day/cost block to its `base` or
        // `days` scalar — the engine's own documented approximation.
        script
            .items
            .iter()
            .find(|i| matches!(i.key.as_deref(), Some("base") | Some("days")))
            .and_then(|i| i.value.as_str())
            .and_then(|s| s.parse::<f64>().ok())
    }
    fn has_active_targeted(&self, actor: u16, category: &str, decision: &str, target: TargetId) -> bool {
        self.alive.contains(&actor)
            && self.active.iter().any(|r| r.category_id == category && r.decision_id == decision && r.target == target)
    }
    fn fire_only_once_taken(&self, actor: u16, category: &str, decision: &str, target: TargetId) -> Option<bool> {
        Some(self.taken_once.contains(&(actor, category.to_string(), decision.to_string(), target)))
    }
    fn cooldown_end(&self, actor: u16, category: &str, decision: &str) -> Option<u32> {
        self.cooldowns.get(&(actor, category.to_string(), decision.to_string())).copied()
    }
    fn can_pay(&self, actor: u16, cost: i32) -> Option<bool> {
        self.pp_known.then(|| self.pp.get(&actor).copied().unwrap_or(0) >= i64::from(cost))
    }
}

impl TestWorld {
    fn resolve(&self, name: &str, root: u16, current: Mini, from: Mini) -> Option<Mini> {
        match name {
            "ROOT" => Some(Mini::Country(root)),
            "FROM" => Some(from),
            "THIS" => Some(current),
            _ => self.tags.get(name).map(|&c| Mini::Country(c)),
        }
    }

    /// Three-valued evaluator for the fixture keywords. An unmodelled
    /// keyword is `None`: unknown, never a pass.
    fn eval(&self, script: &Script, root: u16, current: Mini, from: Mini) -> Option<bool> {
        let mut unknown = false;
        for item in &script.items {
            let key = item.key.as_deref().unwrap_or("");
            match self.eval_one(key, item.op, &item.value, root, current, from) {
                Some(false) => return Some(false),
                None => unknown = true,
                Some(true) => {}
            }
        }
        if unknown { None } else { Some(true) }
    }

    fn eval_one(&self, key: &str, op: Op, v: &ScriptValue, root: u16, current: Mini, from: Mini) -> Option<bool> {
        match key {
            "always" => Some(v.as_str()?.eq_ignore_ascii_case("yes")),
            "tag" | "original_tag" => {
                let Mini::Country(c) = current else { return None };
                Some(self.tags.get(v.as_str()?) == Some(&c))
            }
            "has_country_flag" => {
                let Mini::Country(c) = current else { return None };
                Some(self.flags.contains(&(c, v.as_str()?.to_string())))
            }
            "has_political_power" => {
                let Mini::Country(c) = current else { return None };
                let want: f64 = v.as_str()?.parse().ok()?;
                let have = self.pp.get(&c).copied().unwrap_or(0) as f64;
                Some(match op {
                    Op::Gt => have > want,
                    Op::Lt => have < want,
                    Op::Le => have <= want,
                    _ => have >= want,
                })
            }
            "is_owned_by" => {
                let Mini::State(s) = current else { return None };
                let other = self.resolve(v.as_str()?, root, current, from)?;
                let Mini::Country(o) = other else { return None };
                Some(self.states.get(&s)?.owner == o)
            }
            "is_controlled_by" => {
                let Mini::State(s) = current else { return None };
                let other = self.resolve(v.as_str()?, root, current, from)?;
                let Mini::Country(o) = other else { return None };
                Some(self.states.get(&s)?.controller == o)
            }
            "is_capital" => {
                let Mini::State(s) = current else { return None };
                let st = self.states.get(&s)?;
                // No capital recorded at all: the double cannot decide.
                if st.capital_of.is_empty() {
                    return None;
                }
                Some(st.capital_of.contains(&st.owner) && v.as_str()?.eq_ignore_ascii_case("yes"))
            }
            "is_in_continent" => {
                let Mini::State(s) = current else { return None };
                let id = match v.as_str()? {
                    "europe" => 1,
                    "africa" => 5,
                    "asia" => 6,
                    _ => return None,
                };
                Some(self.states.get(&s)?.continent == id)
            }
            "has_country_leader" => {
                let Mini::Country(c) = current else { return None };
                let b = v.as_block()?;
                let character = b.items.iter().find(|i| i.key.as_deref() == Some("character")).and_then(|i| i.value.as_str())?;
                Some(self.leaders.contains(&(c, character.to_string())))
            }
            "has_dlc" => Some(self.dlcs.contains(v.as_str()?)),
            // Fixture markers: `marker_* = yes` always holds.
            _ if key.starts_with("marker_") => Some(true),
            "NOT" => {
                let b = v.as_block()?;
                self.eval(b, root, current, from).map(|x| !x)
            }
            "AND" => {
                let b = v.as_block()?;
                self.eval(b, root, current, from)
            }
            "OR" => {
                let b = v.as_block()?;
                let mut unknown = false;
                for i in &b.items {
                    match self.eval_one(i.key.as_deref().unwrap_or(""), i.op, &i.value, root, current, from) {
                        Some(true) => return Some(true),
                        None => unknown = true,
                        Some(false) => {}
                    }
                }
                if unknown { None } else { Some(false) }
            }
            // Scope switches used by real and fixture scripts.
            "ROOT" | "FROM" | "THIS" | "OWNER" => {
                let next = match key {
                    "ROOT" => Some(Mini::Country(root)),
                    "FROM" => Some(from),
                    "THIS" => Some(current),
                    _ => match current {
                        Mini::State(s) => self.states.get(&s).map(|st| Mini::Country(st.owner)),
                        _ => None,
                    },
                }?;
                let b = v.as_block()?;
                self.eval(b, root, next, from)
            }
            _ if key.len() == 3 && self.tags.contains_key(key) => {
                let b = v.as_block()?;
                self.eval(b, root, Mini::Country(self.tags[key]), from)
            }
            // Everything else: the double does not model it.
            _ => None,
        }
    }
}

impl TargetedRuntimeExecutor for TestWorld {
    fn pay(&mut self, actor: u16, cost: i32) {
        *self.pp.entry(actor).or_insert(0) -= i64::from(cost);
        self.paid_log.push((actor, cost));
    }
    fn record_taken_once(&mut self, actor: u16, category: &str, decision: &str, target: TargetId) {
        self.taken_once.insert((actor, category.to_string(), decision.to_string(), target));
    }
    fn add_active_targeted(&mut self, record: ActiveTargetedDecision) {
        self.active.push(record);
    }
    fn start_cooldown(&mut self, actor: u16, category: &str, decision: &str, end_day: u32) {
        self.cooldowns.insert((actor, category.to_string(), decision.to_string()), end_day);
    }
    fn remove_active_targeted(&mut self, actor: u16, category: &str, decision: &str, target: TargetId) {
        self.active.retain(|r| !(r.category_id == category && r.decision_id == decision && r.target == target));
        let _ = actor;
    }
    fn run_targeted_effect(&mut self, script: &Script, actor: u16, target: TargetScope) {
        self.effect_log.push((first_key(script), actor, target));
    }
}

// ------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------

fn fixture(src: &str, category: &str, decision: &str) -> TargetedDecisionData {
    let data = TargetedDecisionData::from_str("fixture.txt", src);
    assert!(data.find_record(category, decision).is_some(), "fixture {category}/{decision} did not parse");
    data
}

fn preview(w: &TestWorld, data: &TargetedDecisionData, actor: u16, cat: &str, dec: &str) -> TargetedPreview {
    preview_targeted_decision(w, data, actor, cat, dec).unwrap_or_else(|e| panic!("preview failed for {cat}/{dec}: {e}"))
}

fn issues_of(entry: &TargetedPreviewEntry) -> Vec<&TargetedIssue> {
    entry.issues.iter().collect()
}

fn game_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("AOWW_DATA_DIR").unwrap_or_else(|| "game-data".into()));
    if dir.join("map/definition.csv").exists() {
        return Some(dir);
    }
    eprintln!("skipped: no game data at {} (set AOWW_DATA_DIR)", dir.display());
    if cfg!(feature = "real-data-tests") || std::env::var_os("AOWW_REQUIRE_DATA").is_some() {
        panic!("real-data-tests or AOWW_REQUIRE_DATA requires an install, missing at {}", dir.display());
    }
    None
}

/// Real lookup tables, in the candidate-layer harness's manner: tags from
/// `history/countries` filenames (synthetic stable ids over sorted
/// tags), state ids from the `state.id` field of `history/states`.
fn real_world(game_dir: &Path) -> TestWorld {
    let mut w = TestWorld::default();
    let countries = game_dir.join("history/countries");
    let mut tags = Vec::new();
    for entry in std::fs::read_dir(&countries).expect("read history/countries") {
        let path = entry.expect("country entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("txt") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let bytes = name.as_bytes();
        if name.len() >= 5
            && (bytes[3] == b' ' || bytes[3] == b'-')
            && name[..3].chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            tags.push(name[..3].to_string());
        }
    }
    tags.sort();
    tags.dedup();
    for (i, tag) in tags.iter().enumerate() {
        w.tags.insert(tag.clone(), i as u16);
        w.alive.insert(i as u16);
        w.pp.insert(i as u16, 500);
    }
    let states_dir = game_dir.join("history/states");
    let mut ids = BTreeSet::new();
    for entry in std::fs::read_dir(&states_dir).expect("read history/states") {
        let path = entry.expect("state entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("txt") {
            continue;
        }
        let src = aoww_script::read_text(&path).expect("read state file");
        let (root, _) = aoww_script::parse(&src);
        if let Some(id) = root.get_block("state").and_then(|s| s.get_i64("id")) {
            ids.insert(id as u32);
        }
    }
    assert!(!ids.is_empty(), "no state ids parsed from history/states");
    for &id in &ids {
        w.states.insert(id, TestState { owner: u16::MAX, controller: u16::MAX, continent: 0, capital_of: BTreeSet::new() });
    }
    w.order = ids.into_iter().collect();
    w.pp_known = true;
    w
}

// ------------------------------------------------------------------
// Country and state targets: the full launch flow
// ------------------------------------------------------------------

#[test]
fn target_runtime_country_target_full_launch_flow() {
    let data = fixture(
        "cat = { invite = { targets = { GER FRA } cost = 25 days_remove = 10 \
         complete_effect = { add_political_power = 5 } } }",
        "cat",
        "invite",
    );
    let mut w = TestWorld::new();
    w.day = 100;
    let eng = w.actor("ENG");
    let (ger, fra) = (tag_id(&w, "GER"), tag_id(&w, "FRA"));

    let p = preview(&w, &data, eng, "cat", "invite");
    assert_eq!(p.pool.status, ResolutionStatus::Complete);
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::Country(ger), TargetId::Country(fra)]));
    assert_eq!(p.cost, ResolvedCost::Points(25));
    assert_eq!(p.duration, TargetedDuration::Days(10));
    // Candidates come back ordered by id (FRA=1 before GER=2).
    assert_eq!(p.allowed_targets(), vec![TargetId::Country(fra), TargetId::Country(ger)]);
    for e in &p.entries {
        assert_eq!(e.verdict, TargetedVerdict::Allowed, "issues: {:?}", e.issues);
    }

    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "invite", TargetId::Country(ger)).expect("launch must succeed");
    assert_eq!(plan.actor, eng);
    assert_eq!(plan.category_id, "cat");
    assert_eq!(plan.decision_id, "invite");
    assert_eq!(plan.target, TargetId::Country(ger));
    assert_eq!(plan.target_scope, TargetScope::Country(ger));
    assert_eq!(plan.cost, 25);
    assert_eq!(plan.duration, TargetedDuration::Days(10));
    assert_eq!(plan.day, 100);
    assert_eq!(plan.end_day, 110);
    assert!(!plan.mission);

    assert_eq!(w.paid_log, vec![(eng, 25)]);
    assert_eq!(w.pp[&eng], 175);
    assert_eq!(w.active.len(), 1);
    let a = &w.active[0];
    assert_eq!((a.category_id.as_str(), a.decision_id.as_str()), ("cat", "invite"));
    assert_eq!(a.target, TargetId::Country(ger));
    assert_eq!(a.started_day, 100);
    assert_eq!(a.end_day, 110);
    assert!(!a.mission);
    assert_eq!(w.effect_log, vec![("add_political_power".to_string(), eng, TargetScope::Country(ger))]);
    // A launch is not a cooldown: the active timer is the state.
    assert!(w.cooldowns.is_empty());
}

#[test]
fn target_runtime_state_target_maps_to_internal_index() {
    let data = fixture(
        "cat = { dec = { state_target = yes targets = { 3 5 } days_remove = 5 \
         complete_effect = { add_building_construction = 1 } } }",
        "cat",
        "dec",
    );
    let mut w = TestWorld::new();
    w.day = 7;
    let eng = w.actor("ENG");
    w.add_states(&[3, 5]);

    let p = preview(&w, &data, eng, "cat", "dec");
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::State(3), TargetId::State(5)]));
    assert_eq!(p.cost, ResolvedCost::None);

    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "dec", TargetId::State(3)).expect("state launch must succeed");
    // The FROM scope is the internal index (state 3 has rank 0), not the
    // vanilla id: the id-to-index conversion happened before the script.
    assert_eq!(plan.target_scope, TargetScope::State(0));
    assert_eq!(w.effect_log, vec![("add_building_construction".to_string(), eng, TargetScope::State(0))]);
    assert_eq!(w.active[0].target, TargetId::State(3));
    assert_eq!(w.active[0].end_day, 12);
}

#[test]
fn target_runtime_invalid_state_id_is_refused() {
    let data = fixture("cat = { dec = { state_target = yes targets = { 3 999999 } } }", "cat", "dec");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    w.add_states(&[3, 5]);

    // The pool keeps the valid part and reports the rest.
    let p = preview(&w, &data, eng, "cat", "dec");
    assert_eq!(p.pool.status, ResolutionStatus::Partial);
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::State(3)]));
    assert!(p.pool.diagnostics.iter().any(|d| d.message.contains("999999")));

    // A launch with the wrong id is an invalid target, not a guess.
    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "dec", TargetId::State(999999)).unwrap_err();
    assert_eq!(err, TargetedLaunchError::InvalidTarget);
    // Nothing happened.
    assert!(w.paid_log.is_empty() && w.effect_log.is_empty() && w.active.is_empty());
}

#[test]
fn target_runtime_pool_unknown_blocks_every_launch() {
    let data = fixture("cat = { dec = { targets = ROOT } }", "cat", "dec");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");

    let p = preview(&w, &data, eng, "cat", "dec");
    assert_eq!(p.pool.status, ResolutionStatus::Unknown);
    assert!(p.entries.is_empty());
    assert!(p.allowed_targets().is_empty());
    assert!(p.root_issues.iter().any(|i| matches!(i, TargetedIssue::PoolIncomplete { status: ResolutionStatus::Unknown, .. })));

    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "dec", TargetId::Country(ger)).unwrap_err();
    assert_eq!(err, TargetedLaunchError::TargetNotInCandidates);
}

#[test]
fn target_runtime_partial_pool_keeps_known_candidates_without_claiming_complete() {
    let data = fixture("cat = { dec = { targets = { GER XYZ } } }", "cat", "dec");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");

    let p = preview(&w, &data, eng, "cat", "dec");
    assert_eq!(p.pool.status, ResolutionStatus::Partial);
    assert_eq!(p.allowed_targets(), vec![TargetId::Country(ger)]);
    // The preview says the pool is not complete — the known part is
    // usable but must never be presented as the whole list.
    assert!(p.root_issues.iter().any(|i| matches!(i, TargetedIssue::PoolIncomplete { status: ResolutionStatus::Partial, .. })));

    // The known candidate can still be launched after re-validation.
    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "dec", TargetId::Country(ger)).unwrap();
    assert_eq!(plan.target, TargetId::Country(ger));
}

// ------------------------------------------------------------------
// Hidden, not available, unknown gates
// ------------------------------------------------------------------

#[test]
fn target_runtime_hidden_and_unavailable_are_rejected() {
    let hidden = fixture("cat = { d = { targets = { GER } visible = { always = no } } }", "cat", "d");
    let unavailable = fixture("cat = { d = { targets = { GER } available = { always = no } } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");

    let p = preview(&w, &hidden, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Rejected);
    assert_eq!(p.entries[0].visible, Some(false));
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::GateFailed(TargetedGate::Visible)));

    let p = preview(&w, &unavailable, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Rejected);
    assert_eq!(p.entries[0].available, Some(false));
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::GateFailed(TargetedGate::Available)));

    let err = execute_targeted_launch(&mut w, &unavailable, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(err, TargetedLaunchError::Rejected(_)));
    // The rejection changed nothing.
    assert!(w.paid_log.is_empty() && w.effect_log.is_empty() && w.active.is_empty());
}

#[test]
fn target_runtime_unknown_gate_is_unknown_and_blocks_launch() {
    let data = fixture("cat = { d = { targets = { GER } target_trigger = { totally_unmodelled = yes } } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");

    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Unknown);
    assert_eq!(p.entries[0].target_trigger, None);
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::GateUnknown(TargetedGate::TargetTrigger)));

    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(err, TargetedLaunchError::Unknown(_)));
    assert!(w.paid_log.is_empty() && w.effect_log.is_empty() && w.active.is_empty());
}

#[test]
fn target_runtime_root_gates_run_once_before_target_gates() {
    let data = fixture(
        "cat = { d = { targets = { GER FRA } \
         allowed = { marker_allowed = yes } \
         target_root_trigger = { marker_root = yes } \
         target_trigger = { marker_target = yes } \
         visible = { marker_visible = yes } \
         available = { marker_available = yes } \
         custom_cost_trigger = { marker_custom = yes } } }",
        "cat",
        "d",
    );
    let w = TestWorld::new();
    let eng = w.actor("ENG");
    preview(&w, &data, eng, "cat", "d");
    // Order: allowed, target_root_trigger, then per target
    // target_trigger, visible, available, custom_cost_trigger.
    assert_eq!(
        w.trigger_calls.borrow().as_slice(),
        [
            "marker_allowed",
            "marker_root",
            "marker_target",
            "marker_visible",
            "marker_available",
            "marker_custom",
            "marker_target",
            "marker_visible",
            "marker_available",
            "marker_custom",
        ]
    );

    // A failing root gate rejects every target without evaluating more.
    let blocked = fixture("cat = { d = { targets = { GER FRA } target_root_trigger = { always = no } } }", "cat", "d");
    let p = preview(&w, &blocked, eng, "cat", "d");
    for e in &p.entries {
        assert_eq!(e.verdict, TargetedVerdict::Rejected);
        assert!(issues_of(e).contains(&&TargetedIssue::GateFailed(TargetedGate::TargetRootTrigger)));
    }
}

// ------------------------------------------------------------------
// Cost, funds and unknown numbers
// ------------------------------------------------------------------

#[test]
fn target_runtime_insufficient_funds_rejected_without_changes() {
    let data = fixture("cat = { d = { targets = { GER } cost = 150 } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    w.pp.insert(eng, 100);

    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Rejected);
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::InsufficientPower));

    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(err, TargetedLaunchError::Rejected(_)));
    assert_eq!(w.pp[&eng], 100, "no political power was deducted");
    assert!(w.paid_log.is_empty() && w.active.is_empty() && w.effect_log.is_empty());
}

#[test]
fn target_runtime_unknown_cost_or_funds_never_become_zero() {
    let cost_var = fixture("cat = { d = { targets = { GER } cost = needed_pp } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");

    // The variable is unset: the cost is unknown, not zero.
    let p = preview(&w, &cost_var, eng, "cat", "d");
    assert_eq!(p.cost, ResolvedCost::Unknown);
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Unknown);
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::CostUnknown));
    let err = execute_targeted_launch(&mut w, &cost_var, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(err, TargetedLaunchError::Unknown(_)));

    // Affordability itself unknown: unknown, not allowed.
    w.pp_known = false;
    let fixed = fixture("cat = { d = { targets = { GER } cost = 5 } }", "cat", "d");
    let p = preview(&w, &fixed, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Unknown);
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::PowerUnknown));
}

#[test]
fn target_runtime_variable_cost_and_days_read_live_values() {
    let data = fixture("cat = { d = { targets = { GER } cost = cost_var days_remove = days_var } }", "cat", "d");
    let mut w = TestWorld::new();
    w.day = 50;
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    w.vars.insert((eng, "cost_var".to_string()), 40.0);
    w.vars.insert((eng, "days_var".to_string()), 7.0);

    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.cost, ResolvedCost::Points(40));
    assert_eq!(p.duration, TargetedDuration::Days(7));

    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap();
    assert_eq!(plan.cost, 40);
    assert_eq!(plan.end_day, 57);
    assert_eq!(w.pp[&eng], 160);
}

#[test]
fn target_runtime_permanent_timer_and_negative_clamps() {
    let data = fixture("cat = { d = { targets = { GER } days_remove = -1 } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.duration, TargetedDuration::Permanent);
    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap();
    assert_eq!(plan.end_day, u32::MAX);
    assert_eq!(w.active[0].end_day, u32::MAX);

    // A negative variable clamps to zero like the engine's numbers.
    let neg = fixture("cat = { d = { targets = { GER } days_remove = dvar } }", "cat", "d");
    w.vars.insert((eng, "dvar".to_string()), -5.0);
    let p = preview(&w, &neg, eng, "cat", "d");
    assert_eq!(p.duration, TargetedDuration::Immediate);
}

// ------------------------------------------------------------------
// Duplicate, once-only, cooldown
// ------------------------------------------------------------------

#[test]
fn target_runtime_duplicate_launch_blocked_per_target() {
    let data = fixture("cat = { d = { targets = { GER FRA } days_remove = 10 } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let (ger, fra) = (tag_id(&w, "GER"), tag_id(&w, "FRA"));

    execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap();
    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(&err, TargetedLaunchError::Rejected(i) if i.contains(&TargetedIssue::AlreadyActive)));
    // Each target is its own instance: the other target still launches.
    execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(fra)).unwrap();
    assert_eq!(w.active.len(), 2);
}

#[test]
fn target_runtime_fire_only_once_blocks_same_instance() {
    let data = fixture("cat = { d = { targets = { GER FRA } fire_only_once = yes } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let (ger, fra) = (tag_id(&w, "GER"), tag_id(&w, "FRA"));

    execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap();
    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(&err, TargetedLaunchError::Rejected(i) if i.contains(&TargetedIssue::FireOnlyOnceTaken)));
    // Per-instance semantics: the untouched target is still allowed
    // (engine choice, flagged for vanilla verification in the report).
    let p = preview(&w, &data, eng, "cat", "d");
    let fra_entry = p.entries.iter().find(|e| e.target == TargetId::Country(fra)).unwrap();
    assert_eq!(fra_entry.verdict, TargetedVerdict::Allowed);
}

#[test]
fn target_runtime_unknown_once_record_is_unknown() {
    struct OpaqueOnce(TestWorld);
    impl TargetedRuntimeView for OpaqueOnce {
        fn country_valid(&self, c: aoww_types::CountryId) -> bool {
            self.0.country_valid(c)
        }
        fn day(&self) -> u32 {
            self.0.day()
        }
        fn state_index(&self, id: u32) -> Option<usize> {
            self.0.state_index(id)
        }
        fn state_vanilla_id(&self, i: usize) -> Option<u32> {
            self.0.state_vanilla_id(i)
        }
        fn fill_candidate_context(&self, a: u16, ctx: &mut CandidateContext) {
            self.0.fill_candidate_context(a, ctx)
        }
        fn trigger_actor_scope(&self, s: &Script, a: u16) -> Option<bool> {
            self.0.trigger_actor_scope(s, a)
        }
        fn trigger_target_scope(&self, s: &Script, a: u16, t: TargetScope) -> Option<bool> {
            self.0.trigger_target_scope(s, a, t)
        }
        fn country_number_value(&self, v: &ScriptValue, a: u16) -> Option<f64> {
            self.0.country_number_value(v, a)
        }
        fn country_number_script(&self, s: &Script, a: u16) -> Option<f64> {
            self.0.country_number_script(s, a)
        }
        fn has_active_targeted(&self, a: u16, c: &str, d: &str, t: TargetId) -> bool {
            self.0.has_active_targeted(a, c, d, t)
        }
        fn fire_only_once_taken(&self, _a: u16, _c: &str, _d: &str, _t: TargetId) -> Option<bool> {
            None
        }
        fn cooldown_end(&self, a: u16, c: &str, d: &str) -> Option<u32> {
            self.0.cooldown_end(a, c, d)
        }
        fn can_pay(&self, a: u16, cost: i32) -> Option<bool> {
            self.0.can_pay(a, cost)
        }
    }
    let data = fixture("cat = { d = { targets = { GER } fire_only_once = yes } }", "cat", "d");
    let w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    let wrapper = OpaqueOnce(w);
    let p = preview_targeted_decision(&wrapper, &data, eng, "cat", "d").unwrap();
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Unknown);
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::TakenUnknown));
    assert_eq!(p.entries[0].target, TargetId::Country(ger));
}

#[test]
fn target_runtime_cooldown_after_immediate_decision_ends_on_time() {
    let data = fixture("cat = { d = { targets = { GER } days_re_enable = 30 } }", "cat", "d");
    let mut w = TestWorld::new();
    w.day = 100;
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");

    // Immediate decision: done at once, cooldown starts the same day.
    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap();
    assert_eq!(plan.duration, TargetedDuration::Immediate);
    assert!(w.active.is_empty());
    assert_eq!(w.cooldowns[&(eng, "cat".to_string(), "d".to_string())], 130);

    w.day = 129;
    let p = preview(&w, &data, eng, "cat", "d");
    assert!(issues_of(&p.entries[0]).contains(&&TargetedIssue::CooldownActive { end_day: 130 }));
    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(&err, TargetedLaunchError::Rejected(i) if i.contains(&TargetedIssue::CooldownActive { end_day: 130 })));

    w.day = 130;
    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Allowed);
    execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap();
}

// ------------------------------------------------------------------
// Stale previews, changed eligibility, rejection purity
// ------------------------------------------------------------------

#[test]
fn target_runtime_launch_revalidates_after_eligibility_changes() {
    let data = fixture("cat = { d = { targets = { GER } available = { has_country_flag = gate } cost = 10 } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    w.flags.insert((eng, "gate".to_string()));

    // The preview allows it — and is then thrown away.
    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Allowed);
    let before = w.fingerprint();

    // The flag disappears; the launch re-validates from the live world.
    w.flags.remove(&(eng, "gate".to_string()));
    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert!(matches!(&err, TargetedLaunchError::Rejected(i) if i.contains(&TargetedIssue::GateFailed(TargetedGate::Available))));
    assert_eq!(before, w.fingerprint(), "the refused launch changed nothing");

    // Same for a target that dies between preview and launch.
    w.flags.insert((eng, "gate".to_string()));
    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Allowed);
    w.alive.remove(&ger);
    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert_eq!(err, TargetedLaunchError::InvalidTarget);
}

#[test]
fn target_runtime_rejections_never_change_state() {
    let rejected = fixture("cat = { d = { targets = { GER FRA } visible = { always = no } cost = 500 } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    let before = w.fingerprint();
    let p = preview(&w, &rejected, eng, "cat", "d");
    assert!(p.allowed_targets().is_empty());
    assert!(matches!(
        execute_targeted_launch(&mut w, &rejected, eng, "cat", "d", TargetId::Country(ger)),
        Err(TargetedLaunchError::Rejected(_))
    ));
    assert_eq!(before, w.fingerprint());
}

// ------------------------------------------------------------------
// Active decisions keep their target through completion and cancel
// ------------------------------------------------------------------

#[test]
fn target_runtime_cancel_and_remove_effects_keep_the_target() {
    let data = fixture(
        "cat = { d = { targets = { 5 } days_remove = 10 days_re_enable = 7 \
         cancel_effect = { clr_country_flag = cancelled } \
         remove_effect = { transfer_state_to = FROM } \
         complete_effect = { set_country_flag = started } } }",
        "cat",
        "d",
    );
    let mut w = TestWorld::new();
    w.day = 10;
    let eng = w.actor("ENG");
    w.add_states(&[5]);

    execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::State(5)).unwrap();
    assert_eq!(w.effect_log[0].0, "set_country_flag");
    assert_eq!(w.effect_log[0].2, TargetScope::State(0), "complete effect saw FROM = state");

    // Cancel: the effect runs with the same retained target; the
    // cooldown starts at the actual end day.
    finish_active_targeted(&mut w, &data, eng, "cat", "d", TargetId::State(5), TargetedFinishKind::Cancel).unwrap();
    assert_eq!(w.effect_log[1], ("clr_country_flag".to_string(), eng, TargetScope::State(0)));
    assert!(w.active.is_empty());
    assert_eq!(w.cooldowns[&(eng, "cat".to_string(), "d".to_string())], 17);

    // Finish without an active instance: refused.
    let err = finish_active_targeted(&mut w, &data, eng, "cat", "d", TargetId::State(5), TargetedFinishKind::Remove).unwrap_err();
    assert_eq!(err, TargetedFinishError::NotActive);

    // After the cooldown, remove end-to-end.
    w.day = 17;
    execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::State(5)).unwrap();
    w.day = 27;
    finish_active_targeted(&mut w, &data, eng, "cat", "d", TargetId::State(5), TargetedFinishKind::Remove).unwrap();
    // Log order: launch, cancel, relaunch (complete), remove.
    assert_eq!(w.effect_log[3], ("transfer_state_to".to_string(), eng, TargetScope::State(0)));
    assert_eq!(w.cooldowns[&(eng, "cat".to_string(), "d".to_string())], 34);
}

#[test]
fn target_runtime_mission_timeout_and_manual_completion_keep_target() {
    let data = fixture(
        "cat = { m = { targets = { GER } days_mission_timeout = 20 selectable_mission = yes \
         complete_effect = { add_political_power = 1 } timeout_effect = { clr_country_flag = timed_out } } }",
        "cat",
        "m",
    );
    let mut w = TestWorld::new();
    w.day = 200;
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");

    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "m", TargetId::Country(ger)).unwrap();
    assert!(plan.mission);
    assert_eq!(plan.end_day, 220);
    assert!(w.active[0].mission);
    assert!(w.effect_log.is_empty(), "mission completion effects must wait for completion");

    // Manual completion runs complete_effect with the retained target.
    finish_active_targeted(&mut w, &data, eng, "cat", "m", TargetId::Country(ger), TargetedFinishKind::Complete).unwrap();
    assert_eq!(w.effect_log, vec![("add_political_power".to_string(), eng, TargetScope::Country(ger))]);
    assert!(w.active.is_empty());
    // Completing again: nothing active.
    assert_eq!(
        finish_active_targeted(&mut w, &data, eng, "cat", "m", TargetId::Country(ger), TargetedFinishKind::Complete).unwrap_err(),
        TargetedFinishError::NotActive
    );

    // A decision cannot be "completed" — its complete effect ran at
    // launch, and with an active period the instance exists.
    let dec = fixture("cat = { d = { targets = { GER } days_remove = 10 } }", "cat", "d");
    execute_targeted_launch(&mut w, &dec, eng, "cat", "d", TargetId::Country(ger)).unwrap();
    assert_eq!(
        finish_active_targeted(&mut w, &dec, eng, "cat", "d", TargetId::Country(ger), TargetedFinishKind::Complete).unwrap_err(),
        TargetedFinishError::NotCompletable
    );
    finish_active_targeted(&mut w, &dec, eng, "cat", "d", TargetId::Country(ger), TargetedFinishKind::Cancel).unwrap();

    // Timeout runs timeout_effect with the target.
    execute_targeted_launch(&mut w, &data, eng, "cat", "m", TargetId::Country(ger)).unwrap();
    finish_active_targeted(&mut w, &data, eng, "cat", "m", TargetId::Country(ger), TargetedFinishKind::Timeout).unwrap();
    assert_eq!(w.effect_log.last().unwrap(), &("clr_country_flag".to_string(), eng, TargetScope::Country(ger)));
}

// ------------------------------------------------------------------
// Dynamic candidates through the adapter
// ------------------------------------------------------------------

#[test]
fn target_runtime_named_arrays_and_state_filters_via_adapter() {
    let array = fixture("cat = { d = { target_array = ROOT.core_states state_target = yes } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    w.add_states(&[3, 5]);
    w.core_states.insert(eng, BTreeSet::from([3]));

    let p = preview(&w, &array, eng, "cat", "d");
    assert_eq!(p.pool.status, ResolutionStatus::Complete);
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::State(3)]));

    // A country-typed array.
    let allies = fixture("cat = { d = { target_array = allies } }", "cat", "d");
    w.arrays.insert("allies".to_string(), NamedArrayIds::Country(BTreeSet::from([ger])));
    let p = preview(&w, &allies, eng, "cat", "d");
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::Country(ger)]));

    // A provided but empty array is complete and empty, not unknown.
    w.arrays.insert("allies".to_string(), NamedArrayIds::Country(BTreeSet::new()));
    let p = preview(&w, &allies, eng, "cat", "d");
    assert_eq!(p.pool.status, ResolutionStatus::Complete);
    assert!(p.pool.candidates.is_empty());

    // An ownership filter resolves to the actor's states.
    let owned = fixture("cat = { d = { state_target = any_owned_state } }", "cat", "d");
    w.states.get_mut(&3).unwrap().owner = ger;
    w.states.get_mut(&5).unwrap().owner = eng;
    let p = preview(&w, &owned, eng, "cat", "d");
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::State(5)]));

    // An unknown filter stays unknown; the universe never poses as it.
    let continent = fixture("cat = { d = { state_target = antarctica } }", "cat", "d");
    let p = preview(&w, &continent, eng, "cat", "d");
    assert_eq!(p.pool.status, ResolutionStatus::Unknown);
    assert!(p.pool.candidates.is_empty());
}

#[test]
fn target_runtime_conflict_pool_preserved_and_unlaunchable() {
    let data = fixture("cat = { d = { state_target = yes targets = { GER } } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    let p = preview(&w, &data, eng, "cat", "d");
    assert_eq!(p.pool.status, ResolutionStatus::Conflict);
    assert!(p.pool.candidates.is_empty());
    let err = execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err();
    assert_eq!(err, TargetedLaunchError::TargetNotInCandidates);
}

#[test]
fn target_runtime_invalid_actor_or_decision_refused() {
    let data = fixture("cat = { d = { targets = { GER } } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    assert_eq!(preview_targeted_decision(&w, &data, 77, "cat", "d").unwrap_err(), TargetedLookupError::InvalidActor);
    assert_eq!(preview_targeted_decision(&w, &data, eng, "cat", "nope").unwrap_err(), TargetedLookupError::UnknownDecision);
    assert_eq!(
        execute_targeted_launch(&mut w, &data, 77, "cat", "d", TargetId::Country(ger)).unwrap_err(),
        TargetedLaunchError::InvalidActor
    );
}

#[test]
fn target_runtime_state_filter_parser_matches_vanilla_names() {
    assert!(matches!(parse_state_filter("yes"), Some(StateFilter::Any)));
    assert!(matches!(parse_state_filter("any"), Some(StateFilter::Any)));
    assert!(matches!(parse_state_filter("any_owned_state"), Some(StateFilter::OwnedByActor)));
    assert!(matches!(parse_state_filter("any_controlled_state"), Some(StateFilter::ControlledByActor)));
    assert!(matches!(parse_state_filter("africa"), Some(StateFilter::Continent(5))));
    assert!(parse_state_filter("antarctica").is_none());
    let ctx = static_candidate_context([("GER".to_string(), 1u16)], [3u32, 5]);
    assert_eq!(ctx.country_ids.get("GER"), Some(&1));
    assert_eq!(ctx.valid_state_ids, BTreeSet::from([3, 5]));
    assert_eq!(ctx.state_candidates, ctx.valid_state_ids);
}

#[test]
fn target_runtime_preview_rejects_a_dead_country_target_like_launch() {
    let data = fixture("cat = { d = { targets = { GER } days_remove = 5 } }", "cat", "d");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    w.alive.remove(&ger);
    let p = preview(&w, &data, eng, "cat", "d");
    let entry = p.entries.iter().find(|e| e.target == TargetId::Country(ger)).expect("GER stays a candidate");
    assert_eq!(entry.verdict, TargetedVerdict::Rejected);
    assert!(entry.issues.contains(&TargetedIssue::InvalidTarget));
    assert_eq!(
        execute_targeted_launch(&mut w, &data, eng, "cat", "d", TargetId::Country(ger)).unwrap_err(),
        TargetedLaunchError::InvalidTarget
    );
}

#[test]
fn target_runtime_zero_day_mission_stays_active_for_a_day() {
    let data = fixture(
        "cat = { m = { targets = { GER } days_mission_timeout = 0 selectable_mission = yes \
         timeout_effect = { clr_country_flag = timed_out } } }",
        "cat",
        "m",
    );
    let mut w = TestWorld::new();
    w.day = 40;
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    assert_eq!(preview(&w, &data, eng, "cat", "m").duration, TargetedDuration::Days(1));
    let plan = execute_targeted_launch(&mut w, &data, eng, "cat", "m", TargetId::Country(ger)).unwrap();
    assert_eq!(plan.end_day, 41);
    assert_eq!(w.active.len(), 1, "the mission can still time out");
    finish_active_targeted(&mut w, &data, eng, "cat", "m", TargetId::Country(ger), TargetedFinishKind::Timeout).unwrap();
    assert_eq!(w.effect_log, vec![("clr_country_flag".to_string(), eng, TargetScope::Country(ger))]);
}

#[test]
fn target_runtime_mission_end_starts_no_cooldown_as_the_preview_says() {
    let data =
        fixture("cat = { m = { targets = { GER } days_mission_timeout = 10 days_re_enable = 30 selectable_mission = yes } }", "cat", "m");
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    let ger = tag_id(&w, "GER");
    assert_eq!(preview(&w, &data, eng, "cat", "m").cooldown_days, Some(0));
    execute_targeted_launch(&mut w, &data, eng, "cat", "m", TargetId::Country(ger)).unwrap();
    finish_active_targeted(&mut w, &data, eng, "cat", "m", TargetId::Country(ger), TargetedFinishKind::Complete).unwrap();
    assert!(w.cooldowns.is_empty());
}

#[test]
fn target_runtime_instance_whose_state_vanished_still_ends() {
    let data = fixture(
        "cat = { dec = { state_target = yes targets = { 3 } days_remove = 5 days_re_enable = 4 \
         remove_effect = { add_building_construction = 1 } } }",
        "cat",
        "dec",
    );
    let mut w = TestWorld::new();
    let eng = w.actor("ENG");
    w.add_states(&[3]);
    execute_targeted_launch(&mut w, &data, eng, "cat", "dec", TargetId::State(3)).unwrap();
    w.states.clear();
    w.order.clear();
    finish_active_targeted(&mut w, &data, eng, "cat", "dec", TargetId::State(3), TargetedFinishKind::Remove).unwrap();
    assert!(w.active.is_empty(), "the record no longer leaks");
    assert!(w.effect_log.is_empty(), "no effect runs without a FROM state");
    assert_eq!(w.cooldowns[&(eng, "cat".to_string(), "dec".to_string())], 4);
    assert!(!w.has_active_targeted(eng, "cat", "dec", TargetId::State(3)), "no AlreadyActive block remains");
}

// ------------------------------------------------------------------
// Real data: the loader → candidates → preview chain (game-data)
// ------------------------------------------------------------------

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn target_runtime_real_country_invite_chain() {
    let Some(dir) = game_dir() else { return };
    let data = TargetedDecisionData::load(&dir).expect("load targeted decisions");
    let rec = data
        .find_record("foreign_mio_decisions_category", "invite_GER_henschel_organization")
        .expect("invite_GER_henschel_organization must load");
    assert!(rec.source_file.ends_with("aat_mio_decisions.txt"));
    assert_eq!(rec.cost, DecisionCost::Points(50));
    assert!(rec.fire_only_once);

    let mut w = real_world(&dir);
    w.dlcs.insert("Battle for the Bosporus".to_string());
    w.dlcs.insert("By Blood Alone".to_string());
    let bul = tag_id(&w, "BUL");
    let ger = tag_id(&w, "GER");

    let p = preview(&w, &data, bul, "foreign_mio_decisions_category", "invite_GER_henschel_organization");
    assert_eq!(p.pool.status, ResolutionStatus::Complete);
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::Country(ger)]));
    assert_eq!(p.cost, ResolvedCost::Points(50));
    // `allowed` (tag + DLC) evaluates true, but `visible` calls a
    // scripted trigger the double does not model: honest Unknown.
    let e = &p.entries[0];
    assert_eq!(e.target, TargetId::Country(ger));
    assert_eq!(e.verdict, TargetedVerdict::Unknown);
    assert_eq!(e.visible, None);
    assert!(issues_of(e).contains(&&TargetedIssue::GateUnknown(TargetedGate::Visible)));
    let before = w.fingerprint();
    let err = execute_targeted_launch(
        &mut w,
        &data,
        bul,
        "foreign_mio_decisions_category",
        "invite_GER_henschel_organization",
        TargetId::Country(ger),
    )
    .unwrap_err();
    assert!(matches!(err, TargetedLaunchError::Unknown(_)));
    assert_eq!(before, w.fingerprint(), "unknown eligibility must not launch");
    println!(
        "real country chain: foreign_mio_decisions_category/invite_GER_henschel_organization ({}) actor=BUL pool=Complete entry=Unknown(visible)",
        rec.source_file
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn target_runtime_real_state_invite_chain() {
    let Some(dir) = game_dir() else { return };
    let data = TargetedDecisionData::load(&dir).expect("load targeted decisions");
    let rec = data.find_record("african_union_category", "invite_to_org").expect("invite_to_org must load");
    assert!(rec.source_file.ends_with("African_Union_decisions.txt"));
    assert!(rec.target_trigger.is_some() && rec.target_root_trigger.is_some());

    let w = real_world(&dir);
    let eth = tag_id(&w, "ETH");
    let state_count = w.order.len();
    // The real `visible` gate, evaluated by the double.
    let mut flags_w = w;
    flags_w.flags.insert((eth, "org_of_african_unity_founder".to_string()));
    let w = flags_w;

    let p = preview(&w, &data, eth, "african_union_category", "invite_to_org");
    // `state_target = yes`: the pool is the whole state universe.
    assert_eq!(p.pool.status, ResolutionStatus::Complete);
    assert_eq!(p.pool.candidates.len(), state_count);
    assert!(p.pool.requires_runtime_validation);
    // `target_trigger` uses OWNER/PREV/is_core_of and capital_scope:
    // unmodelled here, so every row is Unknown — none faked as allowed.
    assert_eq!(p.entries.len(), state_count);
    assert!(p.allowed_targets().is_empty());
    for e in p.entries.iter().take(16) {
        assert_eq!(e.verdict, TargetedVerdict::Unknown);
        assert!(issues_of(e).contains(&&TargetedIssue::GateUnknown(TargetedGate::TargetTrigger)));
    }
    let sample = TargetId::State(1);
    let mut launcher = real_world(&dir);
    launcher.flags.insert((eth, "org_of_african_unity_founder".to_string()));
    let err = execute_targeted_launch(&mut launcher, &data, eth, "african_union_category", "invite_to_org", sample).unwrap_err();
    assert!(matches!(err, TargetedLaunchError::Unknown(_)));
    println!(
        "real state chain: african_union_category/invite_to_org ({}) actor=ETH pool=Complete({state_count} states) entries=Unknown(target_trigger)",
        rec.source_file
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn target_runtime_real_launch_aus_hand_bosnia() {
    let Some(dir) = game_dir() else { return };
    let data = TargetedDecisionData::load(&dir).expect("load targeted decisions");
    let cat = "AUS_subjugating_the_lands_of_old_category";
    let dec = "AUS_hand_bosnia_to_our_cro_puppet";
    let rec = data.find_record(cat, dec).expect("AUS_hand_bosnia_to_our_cro_puppet must load");
    assert!(rec.source_file.ends_with("AUS.txt"));
    assert_eq!(rec.cost, DecisionCost::Points(25));
    assert!(rec.fire_only_once);

    let mut w = real_world(&dir);
    w.day = 300;
    let aus = tag_id(&w, "AUS");
    let cro = tag_id(&w, "CRO");
    // The one unmodelled condition, has_country_leader, configured so
    // the whole chain runs; everything else is the real script.
    w.leaders.insert((cro, "CRO_joseph_francis".to_string()));

    let p = preview(&w, &data, aus, cat, dec);
    assert_eq!(p.pool.status, ResolutionStatus::Complete);
    assert_eq!(p.pool.candidates, BTreeSet::from([TargetId::Country(cro)]));
    assert_eq!(p.cost, ResolvedCost::Points(25));
    assert_eq!(p.duration, TargetedDuration::Days(5));
    assert_eq!(p.entries[0].verdict, TargetedVerdict::Allowed, "issues: {:?}", p.entries[0].issues);

    let plan = execute_targeted_launch(&mut w, &data, aus, cat, dec, TargetId::Country(cro)).expect("real launch must succeed");
    assert_eq!(plan.cost, 25);
    assert_eq!(plan.end_day, 305);
    assert_eq!(w.pp[&aus], 475);
    assert_eq!(w.active.len(), 1);
    assert_eq!(w.active[0].target, TargetId::Country(cro));

    // The remove phase keeps FROM = CRO: the real effect script names
    // states 804 and 104 and transfers them to FROM.
    w.day = 305;
    finish_active_targeted(&mut w, &data, aus, cat, dec, TargetId::Country(cro), TargetedFinishKind::Remove).unwrap();
    assert!(w.active.is_empty());
    let last = w.effect_log.last().expect("remove effect ran");
    assert_eq!(last.1, aus);
    assert_eq!(last.2, TargetScope::Country(cro), "remove effect kept the target as FROM");
    assert_eq!(w.taken_once.len(), 1, "fire_only_once recorded");

    // Writing the verification report.
    std::fs::create_dir_all(REPORT_DIR).expect("create report dir");
    let mio = data.find_record("foreign_mio_decisions_category", "invite_GER_henschel_organization").unwrap();
    let au = data.find_record("african_union_category", "invite_to_org").unwrap();
    let report = format!(
        "schema_version: 1\nlayer: targeted decision execution backend\n\
         real_chain_1: foreign_mio_decisions_category/invite_GER_henschel_organization ({})\n\
         real_chain_2: african_union_category/invite_to_org ({})\n\
         real_chain_3: {cat}/{dec} ({})\n",
        mio.source_file, au.source_file, rec.source_file,
    );
    std::fs::write(Path::new(REPORT_DIR).join("summary.txt"), report).expect("write summary");
}
