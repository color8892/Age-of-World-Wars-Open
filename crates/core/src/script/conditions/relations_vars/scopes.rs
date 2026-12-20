use crate::script::effects_extra::event_target_scope;
use crate::script::is_tag;
use crate::script::navy_leaders::script_navy_role;
use crate::script::previous_scope;
use crate::script::tag_index;
use crate::script::variables::world::variable_country_ref;
use crate::script::{ConditionResult, NONE, Op, Scope, ScriptValue, World, yes};
use crate::sim::army_abilities::unit_leader_has_ability;
use crate::sim::army_abilities::unit_leader_leading_army_group;
use crate::sim::leader_sickness::leader_sickness_immune;
use crate::sim::navy_character_traits::navy_leader_has_trait;

/// `condition`'s arms for scope changes (`overlord = {}`, tags and states as scopes) and character conditions; the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_scope_changes_and_characters(
    w: &World,
    key: &str,
    lk: &str,
    op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> ConditionResult {
    let num = || v.as_f64();
    let block = || v.as_block();
    let tag = |s: &ScriptValue| s.as_str().and_then(|t| tag_index(w, t, root, scope));
    // `trigger = yes` asks for the condition, `= no` for its opposite.
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let known = Some::<bool>;
    let res = match (lk, scope) {
        ("is_border_war", Scope::Character(ch)) => ConditionResult::Handled(wanted(crate::sim::border_war::character_in_border_war(w, ch))),
        // Scope changes.
        ("overlord", Scope::Country(subject)) => ConditionResult::handled(|| {
            let Some(master) = w.diplomacy.subjects.overlord.get(subject as usize).copied().flatten() else { return Some(false) };
            crate::script::conditions::all(w, block()?, root, Scope::Country(master))
        }),
        ("prev", _) => ConditionResult::handled(|| {
            let previous = previous_scope(w, scope)?;
            crate::script::conditions::all(w, block()?, root, previous)
        }),
        ("from.from" | "fromfrom", _) => ConditionResult::handled(|| {
            crate::script::conditions::all(w, block()?, root, Scope::State(crate::script::current_from_from_state(w)?))
        }),
        ("from", _) if crate::script::current_from_state(w).is_some() => ConditionResult::handled(|| {
            crate::script::conditions::all(w, block()?, root, Scope::State(crate::script::current_from_state(w)?))
        }),
        // `FROM.owner = { ... }` / `FROM.controller`: the country holding the targeted state.
        ("from.owner" | "from.controller", _) => ConditionResult::handled(|| {
            let i = crate::script::current_from_state(w)?;
            let c = if lk == "from.owner" {
                w.state_owner.get(i).copied().unwrap_or(aoww_types::CountryId::NONE)
            } else {
                aoww_types::CountryId(crate::sim::world_map_state::state_holder(w, i))
            };
            if c == NONE {
                return Some(false);
            }
            crate::script::conditions::all(w, block()?, root, Scope::Country(c.raw()))
        }),
        ("root" | "this" | "from", _) => ConditionResult::Handled({
            let c = if key.eq_ignore_ascii_case("ROOT") { Some(root) } else { tag_index(w, key, root, scope) };
            c.zip(block()).and_then(|(c, b)| crate::script::conditions::all(w, b, root, Scope::Country(c)))
        }),
        // `event_target:name = { ... }`: the block is judged in the scope a script saved under that name;
        // a name nobody saved is no scope at all, and the condition is false.
        (_, _) if key.starts_with("event_target:") => ConditionResult::handled(|| {
            let Some(et) = key.strip_prefix("event_target:") else { return Some(false) };
            let Some(target) = event_target_scope(w, et) else { return Some(false) };
            crate::script::conditions::all(w, block()?, root, target)
        }),
        (_, _) if key.starts_with("var:") => ConditionResult::handled(|| {
            let c = variable_country_ref(w, key, root, scope)?;
            if !w.alive.get(c as usize).copied().unwrap_or(false) {
                return Some(false);
            }
            crate::script::conditions::all(w, block()?, root, Scope::Country(c))
        }),
        (_, _) if is_tag(w, key) => ConditionResult::handled(|| {
            // An alias that fits no country is no scope at all: the condition is false.
            let Some(c) = tag_index(w, key, root, scope) else { return w.st.tag_aliases.contains_key(key).then_some(false) };
            // A country that no longer exists fails every condition.
            if !w.alive.get(c as usize).copied().unwrap_or(false) {
                return Some(false);
            }
            crate::script::conditions::all(w, block()?, root, Scope::Country(c))
        }),
        (k, _) if k.bytes().all(|b| b.is_ascii_digit()) && !k.is_empty() => ConditionResult::handled(|| {
            let i = k.parse().ok().and_then(|id| crate::script::state_by_id(w, id))?;
            crate::script::conditions::all(w, block()?, root, Scope::State(i))
        }),
        _ => ConditionResult::Unhandled,
    };
    if !matches!(res, ConditionResult::Unhandled) {
        return res;
    }
    // A character named by its id: the block is judged in that person's scope.
    if let Some(b) = block()
        && let Some(&ch) = w.people.character_data.by_id.get(key)
    {
        return ConditionResult::handled(|| crate::script::conditions::all(w, b, root, Scope::Character(ch)));
    }
    if (w.st.character_names.contains(lk)
        && (w.people.characters.iter().any(|c_set| c_set.contains(key))
            || w.people.characters.iter().any(|c_set| c_set.iter().any(|name| name.eq_ignore_ascii_case(lk)))))
        || (lk.len() > 4
            && lk.as_bytes().get(3) == Some(&b'_')
            && lk.get(..3).is_some_and(|tag| is_tag(w, tag))
            && block()
                .is_some_and(|b| b.get("is_unit_leader").is_some() || b.get("is_country_leader").is_some() || b.get("has_trait").is_some()))
    {
        return ConditionResult::handled(|| {
            let Some(b) = block() else { return Some(true) };
            Some(b.get_str("is_unit_leader").is_none_or(|s| s != "yes"))
        });
    }
    match (lk, scope) {
        // A person in scope: the traits and rank their file gives them.
        // `has_army_ledger = yes`: one of the character's advisor roles is in the army ledger
        // (`ledger = army` in its file); navy and air likewise.
        ("has_army_ledger" | "has_navy_ledger" | "has_air_ledger", Scope::Character(ch)) => ConditionResult::Handled({
            let ledger = lk.strip_prefix("has_").and_then(|s| s.strip_suffix("_ledger")).unwrap_or("");
            let has = w
                .people
                .character_data
                .characters
                .get(ch as usize)
                .is_some_and(|c| c.advisors.iter().any(|a| a.ledger.as_deref() == Some(ledger)));
            wanted(has)
        }),
        ("is_unit_leader" | "is_field_marshal" | "is_general", Scope::Character(ch)) => ConditionResult::handled(|| {
            let c = w.people.character_data.characters.get(ch as usize)?;
            let l = c.leader.as_ref();
            let has = if lk == "is_unit_leader" {
                l.is_some() || c.navy_leader.is_some()
            } else {
                l.is_some() && (lk != "is_field_marshal" || l.is_some_and(|l| l.is_field_marshal()))
            };
            wanted(has)
        }),
        ("has_trait", Scope::Character(ch)) => ConditionResult::handled(|| {
            let t = v.as_str()?;
            let c = w.people.character_data.characters.get(ch as usize)?;
            match (c.leader.is_some(), c.navy_leader.is_some()) {
                (true, false) => known(crate::sim::character_traits::unit_leader_has_trait(w, ch, t)),
                (false, true) => known(navy_leader_has_trait(w, ch, t)),
                (true, true) if script_navy_role(w, ch) => known(navy_leader_has_trait(w, ch, t)),
                (true, true) => None, // No role discriminator in a bare character trigger.
                _ => known(false),
            }
        }),
        ("has_ability", Scope::Character(ch)) => ConditionResult::Handled(v.as_str().map(|id| unit_leader_has_ability(w, ch, id))),
        ("is_leading_army_group", Scope::Character(ch)) => {
            ConditionResult::Handled(known(unit_leader_leading_army_group(w, ch) == (v.as_str() != Some("no"))))
        }
        ("is_character", Scope::Character(_)) => ConditionResult::Handled(wanted(true)),
        // `has_id = 1207`: the unit leader's `legacy_id`, matched exactly (not "at least").
        ("has_id", Scope::Character(ch)) => ConditionResult::Handled(
            v.as_f64()
                .map(|id| w.people.character_data.characters.get(ch as usize).and_then(|c| c.legacy_id).is_some_and(|l| l as f64 == id)),
        ),
        ("is_country_leader", Scope::Character(ch)) => ConditionResult::Handled({
            let has = w.people.character_data.characters.get(ch as usize).is_some_and(|c| c.country_leader);
            known(has == (v.as_str() != Some("no")))
        }),
        ("is_corps_commander", Scope::Character(ch)) => ConditionResult::Handled({
            let has = w
                .people
                .character_data
                .characters
                .get(ch as usize)
                .and_then(|c| c.leader.as_ref())
                .is_some_and(|l| l.rank == "corps_commander");
            known(has == (v.as_str() != Some("no")))
        }),
        // "This person has an advisor role of that slot."
        ("has_advisor_role", Scope::Character(ch)) => ConditionResult::Handled({
            let has = w
                .people
                .character_data
                .characters
                .get(ch as usize)
                .is_some_and(|c| v.as_str().is_some_and(|slot| c.advisors.iter().any(|a| a.slot == slot)));
            known(has)
        }),
        // `has_unit_leader_flag` is the deprecated name of the same check.
        ("has_character_flag" | "has_unit_leader_flag", Scope::Character(ch)) => ConditionResult::Handled({
            let flag = v.as_str().or_else(|| block().and_then(|b| b.get_str("flag")));
            let has = flag.is_some_and(|f| {
                w.people.character_flags.get(ch as usize).is_some_and(|fs| fs.contains(f))
                    || (f == "recently_sick" && leader_sickness_immune(w, ch, crate::sim::nuclear_strikes::military_hour(w)))
            });
            known(has)
        }),
        // "This person fills a slot of that kind" (their file gives them
        // the office); with no value, whether they hold any office.
        ("is_character_slot", Scope::Character(ch)) => ConditionResult::Handled({
            let roles = w.people.character_data.characters.get(ch as usize).map(|c| c.advisors.as_slice()).unwrap_or(&[]);
            known(match v.as_str() {
                Some(slot) => roles.iter().any(|a| a.slot == slot),
                None => !roles.is_empty(),
            })
        }),
        // "This person serves the country as a political advisor now":
        // the office is one of the country's ideas.
        ("is_political_advisor", Scope::Character(ch)) => ConditionResult::Handled({
            let owner = crate::script::character_country(w, ch);
            let held = w.people.character_data.characters.get(ch as usize).is_some_and(|c| {
                c.advisors.iter().any(|a| {
                    a.slot == "political_advisor" && w.politics.ideas.get(owner as usize).is_some_and(|ids| ids.contains(&a.token))
                })
            });
            wanted(held)
        }),
        // A country tag as a scope: `SPA = { has_war = no }` asks the
        // question in that country's place (`ROOT` stays the original).
        (_, scope) if block().is_some() && is_tag(w, key) => ConditionResult::Handled({
            let target = tag_index(w, key, root, scope);
            match (target, block()) {
                (Some(c), Some(b)) => crate::script::conditions::all(w, b, root, Scope::Country(c)),
                _ => None,
            }
        }),
        _ => ConditionResult::Unhandled,
    }
}
