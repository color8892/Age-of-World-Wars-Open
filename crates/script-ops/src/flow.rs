//! Control flow without a world dependency. The evaluation module limits recursion and Core resolves scopes.
use aoww_script::{Op, ScriptItem};

pub fn lower(s: &str) -> std::borrow::Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) { s.to_ascii_lowercase().into() } else { s.into() }
}

/// Keys to skip when evaluating a slice of [`ScriptItem`]s without cloning.
#[derive(Clone, Copy)]
pub enum SkipKeys {
    None,
    Limit,
    Tooltip,
    OriginalTagToCheck,
    FactorAndAdd,
}

impl SkipKeys {
    #[inline]
    fn should_skip(self, key: &str) -> bool {
        match self {
            Self::None => false,
            Self::Limit => key.eq_ignore_ascii_case("limit"),
            Self::Tooltip => key == "tooltip",
            Self::OriginalTagToCheck => key == "original_tag_to_check",
            Self::FactorAndAdd => key.eq_ignore_ascii_case("factor") || key.eq_ignore_ascii_case("add"),
        }
    }
}

pub fn any(results: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let mut seen = false;
    let mut unknown = false;
    for result in results {
        seen = true;
        match result {
            Some(true) => return Some(true),
            None => unknown = true,
            Some(false) => {}
        }
    }
    if unknown || !seen { None } else { Some(false) }
}

pub fn all_items(
    items: &[ScriptItem],
    skip: SkipKeys,
    isolated: impl Fn() -> bool,
    condition: &mut dyn FnMut(&str, &str, &ScriptItem) -> Option<bool>,
    block: &mut dyn FnMut(&[ScriptItem], SkipKeys) -> Option<bool>,
) -> Option<bool> {
    let mut unknown = false;
    // Whether an earlier branch of the current chain was taken.
    let mut chain: Option<Option<bool>> = None;
    for i in items {
        let key = i.key.as_deref().unwrap_or("");
        if skip.should_skip(key) {
            continue;
        }
        let lk = lower(key);
        let result = match &*lk {
            "if" | "else_if" | "else" => {
                if isolated() {
                    if i.op != Op::Eq {
                        return None;
                    }
                    let b = i.value.as_block()?;
                    let mut limits = b.items.iter().filter(|item| item.key.as_deref().is_some_and(|key| key.eq_ignore_ascii_case("limit")));
                    if let Some(limit) = limits.next()
                        && (limit.op != Op::Eq || limit.value.as_block().is_none() || limits.next().is_some())
                    {
                        return None;
                    }
                }
                if lk != "if" && chain.is_none() {
                    continue;
                }
                let Some(b) = i.value.as_block() else { continue };
                let limit = if lk == "else" {
                    Some(true)
                } else {
                    b.items
                        .iter()
                        .find(|x| x.key.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("limit")))
                        .and_then(|l| l.value.as_block())
                        .map_or(Some(true), |l| block(&l.items, SkipKeys::None))
                };
                let earlier = if lk == "if" { Some(false) } else { chain.unwrap_or(Some(false)) };
                let taken = match (earlier, limit) {
                    (Some(true), _) | (_, Some(false)) => Some(false),
                    (Some(false), Some(true)) => Some(true),
                    _ => None,
                };
                chain = if lk == "else" {
                    None
                } else {
                    Some(match (earlier, limit) {
                        (Some(true), _) => Some(true),
                        (Some(false), l) => l,
                        _ => None,
                    })
                };
                match taken {
                    Some(false) => Some(true),
                    Some(true) => block(&b.items, SkipKeys::Limit),
                    None => block(&b.items, SkipKeys::Limit).filter(|&x| x),
                }
            }
            _ => {
                chain = None;
                condition(key, &lk, i)
            }
        };
        match result {
            Some(false) => return Some(false),
            None => unknown = true,
            Some(true) => {}
        }
    }
    if unknown { None } else { Some(true) }
}

/// One chain per effect block. A skipped limit must not consume randomness.
#[derive(Default)]
pub struct EffectChain(Option<bool>);

impl EffectChain {
    pub fn select(&mut self, key: &str, limit: impl FnOnce() -> Option<bool>) -> Result<bool, &'static str> {
        let run = match key {
            "if" => limit().ok_or("if.limit")?,
            "else_if" if self.0 != Some(false) => return Ok(false),
            "else_if" => limit().ok_or("else_if.limit")?,
            "else" => return Ok(self.0.take() == Some(false)),
            _ => return Err("unknown branch"),
        };
        self.0 = Some(run);
        Ok(run)
    }
}

/// Conservatively returns `true` if `script` might mutate anything observed by
/// `World::recruitment_source_signature`. Only provably disjoint no-ops,
/// tooltips, event-queuing, and recursive control blocks return `false`.
pub fn script_may_affect_recruitment(script: &aoww_script::Script) -> bool {
    for item in &script.items {
        let Some(key) = item.key.as_deref() else { continue };
        let lk = lower(key);
        match &*lk {
            "if" | "else_if" | "else" | "hidden_effect" | "custom_override_tooltip" => {
                if let Some(b) = item.value.as_block()
                    && script_may_affect_recruitment(b)
                {
                    return true;
                }
            }
            "limit"
            | "country_event"
            | "news_event"
            | "state_event"
            | "unit_leader_event"
            | "log"
            | "play_song"
            | "tooltip"
            | "custom_effect_tooltip"
            | "effect_tooltip"
            | "event_option_tooltip"
            | "show_ideas_tooltip"
            | "show_effect_tooltip"
            | "show_modifiers"
            | "show_mio_tooltip"
            | "unlock_mio_trait_tooltip"
            | "unlock_military_industrial_organization_tooltip"
            | "show_state_in_tooltip"
            | "unlock_decision_tooltip"
            | "unlock_decision_category_tooltip"
            | "activate_mission_tooltip"
            | "show_unit_leaders_tooltip"
            | "character_list_tooltip"
            | "mark_focus_tree_layout_dirty"
            | "set_province_name"
            | "set_state_name"
            | "set_party_name"
            | "set_portraits"
            | "add_opinion_modifier"
            | "reverse_add_opinion_modifier"
            | "add_ai_strategy" => {}
            _ => return true,
        }
    }
    false
}

/// Isolated triggers require a block assigned with a single equals sign for controls.
pub fn valid_isolated_control(key: &str, op: Op, value: &aoww_script::ScriptValue) -> bool {
    !matches!(key, "not" | "or" | "and" | "hidden_trigger" | "custom_trigger_tooltip" | "custom_override_tooltip")
        || (op == Op::Eq && value.as_block().is_some())
}
