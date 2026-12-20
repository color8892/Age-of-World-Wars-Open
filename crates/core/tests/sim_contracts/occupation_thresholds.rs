use aoww_core::occupation_thresholds::{
    ActiveThreshold, ActiveThresholds, ThresholdDefinition, ThresholdHooks, Transition, TransitionError, add_pass, commit_addition,
    commit_removal, remove_pass, select_removals,
};
use aoww_core::save::{Bin, Saveable};
use std::collections::{BTreeMap, BTreeSet};

fn definition(id: &str, threshold: i64, margin: i64) -> ThresholdDefinition {
    ThresholdDefinition { id: id.into(), threshold_raw: Some(threshold), margin_raw: Some(margin), is_dynamic: false }
}

#[derive(Default)]
struct Context {
    flags: BTreeSet<String>,
    effects: Vec<String>,
    gates: Vec<String>,
    fail_effect: Option<String>,
}

enum Gate {
    Value(Option<bool>),
    Flag(&'static str),
}
#[derive(Default)]
struct Hooks {
    definitions: BTreeMap<String, ThresholdDefinition>,
    gates: BTreeMap<String, Gate>,
    enable_flag: BTreeMap<String, String>,
    disable_flag: BTreeMap<String, String>,
    attachments: BTreeMap<String, Option<bool>>,
}
impl Hooks {
    fn new(definitions: &[ThresholdDefinition]) -> Self {
        Self { definitions: definitions.iter().cloned().map(|d| (d.id.clone(), d)).collect(), ..Self::default() }
    }
}
impl ThresholdHooks<Context> for Hooks {
    fn definition(&mut self, _: &mut Context, id: &str) -> Option<ThresholdDefinition> {
        self.definitions.get(id).cloned()
    }
    fn visible(&mut self, context: &mut Context, definition: &ThresholdDefinition) -> Option<bool> {
        context.gates.push(definition.id.clone());
        match self.gates.get(&definition.id) {
            Some(Gate::Value(value)) => *value,
            Some(Gate::Flag(flag)) => Some(context.flags.contains(*flag)),
            None => Some(true),
        }
    }
    fn enabled(&mut self, _: &mut Context, _: &ThresholdDefinition) -> Option<bool> {
        Some(true)
    }
    fn attached(&mut self, _: &mut Context, definition: &ThresholdDefinition) -> Option<bool> {
        self.attachments.get(&definition.id).copied().unwrap_or(Some(true))
    }
    fn effect(
        &mut self,
        context: &mut Context,
        transition: Transition,
        definition: &ThresholdDefinition,
        active: &[ActiveThreshold],
    ) -> Result<(), String> {
        let present = active.iter().any(|entry| entry.id == definition.id);
        assert_eq!(present, transition == Transition::Enable, "membership commits before effect");
        context.effects.push(format!("{transition:?}:{}", definition.id));
        let flag = match transition {
            Transition::Enable => self.enable_flag.get(&definition.id),
            Transition::Disable => self.disable_flag.get(&definition.id),
        };
        if let Some(flag) = flag {
            context.flags.insert(flag.clone());
        }
        if context.fail_effect.as_ref() == Some(&definition.id) {
            return Err("effect stopped".into());
        }
        Ok(())
    }
}

#[test]
fn occupation_threshold_hysteresis_and_zero_margin_keep_native_refresh_transitions() {
    let definitions = [definition("forty", 4_000_000, 200_000)];
    let (mut active, mut context, mut hooks) = (ActiveThresholds::default(), Context::default(), Hooks::new(&definitions));
    assert_eq!(add_pass(&mut active, &definitions, 3_999_999, &mut context, &mut hooks), Ok(0));
    assert_eq!(add_pass(&mut active, &definitions, 4_000_000, &mut context, &mut hooks), Ok(1));
    assert_eq!(remove_pass(&mut active, 3_800_001, &mut context, &mut hooks), Ok(0));
    assert_eq!(remove_pass(&mut active, 3_800_000, &mut context, &mut hooks), Ok(1));
    assert!(active.entries().is_empty());
    assert_eq!(context.effects, ["Enable:forty", "Disable:forty"]);

    let zero = [definition("zero_margin", 4_000_000, 0)];
    hooks = Hooks::new(&zero);
    assert_eq!(add_pass(&mut active, &zero, 4_000_000, &mut context, &mut hooks), Ok(1));
    context.effects.clear();
    assert_eq!(remove_pass(&mut active, 4_000_000, &mut context, &mut hooks), Ok(1));
    assert_eq!(add_pass(&mut active, &zero, 4_000_000, &mut context, &mut hooks), Ok(1));
    assert_eq!(context.effects, ["Disable:zero_margin", "Enable:zero_margin"]);
    // Addition alone is a retry of occupied membership, not another refresh.
    assert_eq!(add_pass(&mut active, &zero, 4_000_000, &mut context, &mut hooks), Ok(0));
    assert_eq!(context.effects.len(), 2);
}

#[test]
fn occupation_threshold_caller_orders_both_removes_before_both_adds() {
    let a = [definition("resistance", 10, 0)];
    let b = [definition("compliance", 20, 0)];
    let (mut left, mut right, mut context) = (ActiveThresholds::default(), ActiveThresholds::default(), Context::default());
    let mut hooks = Hooks::new(&[a[0].clone(), b[0].clone()]);
    add_pass(&mut left, &a, 10, &mut context, &mut hooks).unwrap();
    add_pass(&mut right, &b, 20, &mut context, &mut hooks).unwrap();
    context.effects.clear();
    remove_pass(&mut left, 10, &mut context, &mut hooks).unwrap();
    remove_pass(&mut right, 20, &mut context, &mut hooks).unwrap();
    add_pass(&mut left, &a, 10, &mut context, &mut hooks).unwrap();
    add_pass(&mut right, &b, 20, &mut context, &mut hooks).unwrap();
    assert_eq!(context.effects, ["Disable:resistance", "Disable:compliance", "Enable:resistance", "Enable:compliance"]);
}

#[test]
fn occupation_threshold_remove_selection_precedes_callbacks_but_next_pass_sees_them() {
    let definitions = [definition("first", 10, 0), definition("second", 20, 0)];
    let mut hooks = Hooks::new(&definitions);
    let (mut active, mut context) = (ActiveThresholds::default(), Context::default());
    add_pass(&mut active, &definitions, 30, &mut context, &mut hooks).unwrap();
    hooks.gates.insert("first".into(), Gate::Value(Some(false)));
    hooks.gates.insert("second".into(), Gate::Flag("rescued"));
    hooks.disable_flag.insert("first".into(), "rescued".into());
    context.effects.clear();
    // Both are selected while rescued=false. First's callback cannot rescue
    // second after selection, even though the context is shared and mutable.
    assert_eq!(remove_pass(&mut active, 30, &mut context, &mut hooks), Ok(2));
    assert!(context.flags.contains("rescued"));
    assert_eq!(context.effects, ["Disable:first", "Disable:second"]);

    let mut left = ActiveThresholds::from_entries(vec![ActiveThreshold { id: "first".into(), threshold_raw: 10 }]).unwrap();
    let mut right = ActiveThresholds::from_entries(vec![ActiveThreshold { id: "second".into(), threshold_raw: 20 }]).unwrap();
    context.flags.clear();
    context.effects.clear();
    assert_eq!(remove_pass(&mut left, 30, &mut context, &mut hooks), Ok(1));
    assert_eq!(remove_pass(&mut right, 30, &mut context, &mut hooks), Ok(0));
    assert_eq!(right.entries()[0].id, "second");
    assert_eq!(context.effects, ["Disable:first"]);
}

#[test]
fn occupation_threshold_same_raw_winner_and_add_gates_follow_live_callback_context() {
    // Caller order, not alphabetical ID order, decides the eligible tie.
    let definitions = [definition("z_first", 10, 1), definition("a_tie", 10, 1), definition("later", 20, 1)];
    let mut hooks = Hooks::new(&definitions);
    hooks.enable_flag.insert("z_first".into(), "enabled_later".into());
    hooks.gates.insert("a_tie".into(), Gate::Value(None));
    hooks.gates.insert("later".into(), Gate::Flag("enabled_later"));
    let (mut active, mut context) = (ActiveThresholds::default(), Context::default());
    assert_eq!(add_pass(&mut active, &definitions, 30, &mut context, &mut hooks), Ok(2));
    assert_eq!(active.entries().iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["z_first", "later"]);
    assert_eq!(context.gates, ["z_first", "later"], "blocked equal threshold does not evaluate its Unknown gate");
    assert_eq!(context.effects, ["Enable:z_first", "Enable:later"]);
    // Existing winner remains even if an earlier candidate is now eligible.
    let earlier = [definition("earlier", 10, 1)];
    assert_eq!(add_pass(&mut active, &earlier, 30, &mut context, &mut hooks), Ok(0));

    let mut empty = ActiveThresholds::default();
    hooks.gates.insert("z_first".into(), Gate::Value(Some(false)));
    hooks.gates.insert("a_tie".into(), Gate::Value(Some(true)));
    assert_eq!(add_pass(&mut empty, &definitions[..2], 30, &mut context, &mut hooks), Ok(1));
    assert_eq!(empty.entries()[0].id, "a_tie");
}

#[test]
fn occupation_threshold_unknown_has_explicit_error_and_preserves_documented_prefix() {
    let definitions = [definition("first", 10, 1), definition("second", 20, 1)];
    let mut hooks = Hooks::new(&definitions);
    hooks.gates.insert("second".into(), Gate::Value(None));
    let (mut active, mut context) = (ActiveThresholds::default(), Context::default());
    assert_eq!(
        add_pass(&mut active, &definitions, 30, &mut context, &mut hooks),
        Err(TransitionError::Unknown { id: "second".into(), input: "visible" })
    );
    assert_eq!(active.entries().len(), 1);
    assert_eq!(context.effects, ["Enable:first"]);
    hooks.gates.insert("second".into(), Gate::Value(Some(true)));
    assert_eq!(add_pass(&mut active, &definitions, 30, &mut context, &mut hooks), Ok(1));
    assert_eq!(context.effects, ["Enable:first", "Enable:second"], "retry does not invent a callback for first");
    hooks.gates.insert("first".into(), Gate::Value(Some(false)));
    hooks.gates.insert("second".into(), Gate::Value(None));
    let before = active.clone();
    context.effects.clear();
    assert_eq!(
        remove_pass(&mut active, 30, &mut context, &mut hooks),
        Err(TransitionError::Unknown { id: "second".into(), input: "visible" })
    );
    assert_eq!(active, before, "selection error occurs before disable mutation");
    assert!(context.effects.is_empty());
    hooks.gates.insert("second".into(), Gate::Value(Some(true)));
    assert_eq!(remove_pass(&mut active, 30, &mut context, &mut hooks), Ok(1));
    assert_eq!(context.effects, ["Disable:first"]);
}

fn encode(active: &mut ActiveThresholds) -> Vec<u8> {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    active.state(&mut b);
    b.written().unwrap()
}
fn decode(bytes: Vec<u8>) -> Result<ActiveThresholds, String> {
    let mut b = Bin::reader(bytes);
    b.header(&mut aoww_core::save::Header::default());
    let mut active = ActiveThresholds::default();
    active.state(&mut b);
    b.done()?;
    Ok(active)
}

#[test]
fn occupation_threshold_committed_effect_error_and_component_save_do_not_replay_callbacks() {
    let definitions = [definition("first", 10, 1), definition("second", 20, 1)];
    let (mut active, mut context, mut hooks) = (ActiveThresholds::default(), Context::default(), Hooks::new(&definitions));
    context.fail_effect = Some("first".into());
    assert!(matches!(
        add_pass(&mut active, &definitions, 30, &mut context, &mut hooks),
        Err(TransitionError::Effect { transition: Transition::Enable, .. })
    ));
    assert_eq!(active.entries()[0].id, "first");
    let bytes = encode(&mut active);
    let mut loaded = decode(bytes.clone()).unwrap();
    assert_eq!(encode(&mut loaded), bytes);
    context.fail_effect = None;
    assert_eq!(add_pass(&mut loaded, &definitions, 30, &mut context, &mut hooks), Ok(1));
    assert_eq!(context.effects, ["Enable:first", "Enable:second"]);
    context.effects.clear();
    context.fail_effect = Some("first".into());
    assert!(matches!(
        remove_pass(&mut loaded, 0, &mut context, &mut hooks),
        Err(TransitionError::Effect { transition: Transition::Disable, .. })
    ));
    assert_eq!(loaded.entries()[0].id, "second");
    context.fail_effect = None;
    assert_eq!(remove_pass(&mut loaded, 0, &mut context, &mut hooks), Ok(1));
    assert_eq!(context.effects, ["Disable:first", "Disable:second"]);
}

#[test]
fn occupation_threshold_dynamic_attachment_and_arithmetic_unknown_are_not_false() {
    let mut dynamic = definition("dynamic", 10, 2);
    dynamic.is_dynamic = true;
    let mut hooks = Hooks::new(&[dynamic.clone()]);
    let (mut active, mut context) = (ActiveThresholds::default(), Context::default());
    add_pass(&mut active, &[dynamic], 20, &mut context, &mut hooks).unwrap();
    hooks.attachments.insert("dynamic".into(), None);
    assert_eq!(
        remove_pass(&mut active, 20, &mut context, &mut hooks),
        Err(TransitionError::Unknown { id: "dynamic".into(), input: "attachment" })
    );
    hooks.attachments.insert("dynamic".into(), Some(false));
    assert_eq!(remove_pass(&mut active, 20, &mut context, &mut hooks), Ok(1));
    let impossible = definition("overflow", i64::MAX, -1);
    hooks = Hooks::new(std::slice::from_ref(&impossible));
    add_pass(&mut active, &[impossible], i64::MAX, &mut context, &mut hooks).unwrap();
    assert_eq!(remove_pass(&mut active, i64::MAX, &mut context, &mut hooks), Err(TransitionError::Arithmetic { id: "overflow".into() }));
    assert_eq!(active.entries().len(), 1);
}

#[test]
fn occupation_threshold_active_codec_rejects_unordered_duplicate_or_invalid_identity() {
    let entry = |id: &str, raw| ActiveThreshold { id: id.into(), threshold_raw: raw };
    for invalid in [
        vec![entry("a", 20), entry("b", 10)],
        vec![entry("a", 10), entry("b", 10)],
        vec![entry("a", 10), entry("a", 20)],
        vec![entry("", 10)],
    ] {
        assert_eq!(ActiveThresholds::from_entries(invalid.clone()), Err(TransitionError::InvalidActive));
        // Emit raw malformed vector to test the actual reader validation, not
        // only the constructor. No World migration or atomic load is claimed.
        let mut b = Bin::writer();
        b.header(&mut aoww_core::save::Header::default());
        b.vec(&mut invalid.clone());
        assert!(decode(b.written().unwrap()).unwrap_err().contains("invalid active occupation thresholds"));
    }
    let mut valid = ActiveThresholds::from_entries(vec![entry("a", -1), entry("b", 20)]).unwrap();
    let bytes = encode(&mut valid);
    assert_eq!(decode(bytes.clone()).unwrap(), valid);
    assert!(decode(bytes[..bytes.len() - 1].to_vec()).is_err());
}

#[test]
fn occupation_threshold_split_selection_keeps_book_installed_until_each_commit() {
    let definitions = [definition("first", 10, 0), definition("second", 20, 0)];
    let mut active = ActiveThresholds::default();
    for entry in &definitions {
        assert_eq!(commit_addition(&mut active, entry), Ok(true));
    }
    let snapshot = active.clone();
    let (mut context, mut hooks) = (Context::default(), Hooks::new(&definitions));
    let selected = select_removals(&snapshot, 0, &mut context, &mut hooks).unwrap();
    assert_eq!(selected, definitions);
    assert_eq!(active, snapshot, "selection does not replace the installed book");
    assert!(context.effects.is_empty());
    commit_removal(&mut active, &selected[0]).unwrap();
    hooks.effect(&mut context, Transition::Disable, &selected[0], active.entries()).unwrap();
    assert_eq!(active.entries(), &[ActiveThreshold { id: "second".into(), threshold_raw: 20 }]);
    commit_removal(&mut active, &selected[1]).unwrap();
    hooks.effect(&mut context, Transition::Disable, &selected[1], active.entries()).unwrap();
    assert!(active.entries().is_empty());
    assert_eq!(context.effects, ["Disable:first", "Disable:second"]);
}

#[test]
fn occupation_threshold_stale_removal_cannot_delete_replaced_winner_or_moved_id() {
    let old = definition("old", 10, 0);
    let replacement = definition("replacement", 10, 0);
    let mut active = ActiveThresholds::default();
    commit_addition(&mut active, &old).unwrap();
    let (mut context, mut hooks) = (Context::default(), Hooks::new(std::slice::from_ref(&old)));
    let selected = select_removals(&active.clone(), 0, &mut context, &mut hooks).unwrap();
    commit_removal(&mut active, &old).unwrap();
    commit_addition(&mut active, &replacement).unwrap();
    let before = active.clone();
    assert_eq!(commit_removal(&mut active, &selected[0]), Err(TransitionError::DefinitionMismatch { id: "old".into() }));
    assert_eq!(active, before, "stale raw position does not identify its new winner");
    commit_removal(&mut active, &replacement).unwrap();
    let moved = definition("old", 20, 0);
    commit_addition(&mut active, &moved).unwrap();
    let before = active.clone();
    assert!(matches!(commit_removal(&mut active, &selected[0]), Err(TransitionError::DefinitionMismatch { .. })));
    assert_eq!(active, before, "same ID at another raw threshold is not the selected entry");
    commit_removal(&mut active, &moved).unwrap();
    assert!(matches!(commit_removal(&mut active, &moved), Err(TransitionError::DefinitionMismatch { .. })));
    assert!(context.effects.is_empty(), "commit helpers never dispatch callbacks");
}

#[test]
fn occupation_threshold_add_commit_rechecks_winner_and_rejects_identity_conflicts() {
    let first = definition("first", 10, 0);
    let rival = definition("rival", 10, 0);
    let mut active = ActiveThresholds::default();
    // A gate could have admitted rival before another callback installed first.
    assert_eq!(commit_addition(&mut active, &first), Ok(true));
    let before = active.clone();
    assert_eq!(commit_addition(&mut active, &rival), Ok(false));
    assert_eq!(commit_addition(&mut active, &first), Ok(false));
    for invalid in [definition("first", 20, 0), definition("", 20, 0)] {
        assert!(matches!(commit_addition(&mut active, &invalid), Err(TransitionError::DefinitionMismatch { .. })));
        assert_eq!(active, before);
    }
    let mut unknown = definition("unknown", 20, 0);
    unknown.threshold_raw = None;
    assert_eq!(commit_addition(&mut active, &unknown), Err(TransitionError::Unknown { id: "unknown".into(), input: "threshold" }));
    assert_eq!(commit_removal(&mut active, &unknown), Err(TransitionError::Unknown { id: "unknown".into(), input: "threshold" }));
    assert_eq!(active, before);
}
