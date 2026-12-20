//! Native staged coup gates and outcome, using the existing dynamic civil war engine.
use crate::IntelHost;
use crate::intel_networks::has_operation_token;
use aoww_country::politics::Ideology::{self, Communism, Democratic, Fascism, Neutrality};
use aoww_data::world_data::PARTIES;
use aoww_script::{Script, parse};
use aoww_types::CountryId;
use aoww_world::types::RunningOperation;
use aoww_world::{World, state_holder, state_of_province};

fn party(ideology: Ideology) -> &'static str {
    match ideology {
        Democratic => "democratic",
        Fascism => "fascism",
        Communism => "communism",
        Neutrality => "neutrality",
    }
}
/// Native allows a controlled noncapital state. The engine selects the lowest
/// native state id deterministically and exposes it before acceptance.
pub fn intelligence_coup_parameters(host: &dyn IntelHost, w: &World, owner: CountryId, target: u16) -> Result<(String, u16), String> {
    if owner == target || w.alive.get(owner.index()) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return Err("coup requires an active foreign country".into());
    }
    match aoww_world::shared_reads::game_rule(w, "allow_coups") {
        Some("FREE") => {}
        Some("AI_ONLY") if !w.focus.manual.get(target as usize).copied().unwrap_or(false) => {}
        _ => return Err("game rule blocks coups against this country".into()),
    }
    if aoww_world::shared_reads::in_civil_war(w, target) {
        return Err("target already has a civil war".into());
    }
    let (Some(&owner_ideo), Some(&target_ideo)) = (w.politics.ideology.get(owner.index()), w.politics.ideology.get(target as usize)) else {
        return Err("coup requires an active foreign country".into());
    };
    if owner_ideo == target_ideo {
        return Err("coup needs a different ruling ideology".into());
    }
    let ideology = party(owner_ideo);
    let index = PARTIES.iter().position(|&id| id == ideology).ok_or("unknown ideology")?;
    if w.politics.popularity.get(target as usize).and_then(|p| p.get(index)).copied().unwrap_or(0.0) <= 0.2 {
        return Err("coup ideology needs more than 20 percent target popularity".into());
    }
    let stability = aoww_world::shared_reads::stability_eff(w, target) as f64 / 1000.0;
    let peace = !w.wars.any(target);
    if !(stability < 0.35 || peace && (stability < 0.5 || !w.st.major.get(target as usize).copied().unwrap_or(false) && stability < 0.7)) {
        return Err("target stability is too high for a coup".into());
    }
    if host.free_dynamic_country(w).is_none() {
        return Err("no free dynamic country for the civil war".into());
    }
    if w.state_owner.iter().filter(|&&owner| owner == target).count() < 2 {
        return Err("coup needs at least two target-owned states".into());
    }
    let capital = w.capital.get(target as usize).and_then(|c| state_of_province(w, c.raw()));
    let state =
        w.st.states
            .iter()
            .enumerate()
            .filter(|(s, _)| Some(*s) != capital && w.state_owner.get(*s).is_some_and(|&o| o == target) && state_holder(w, *s) == target)
            .min_by_key(|(_, state)| state.id)
            .map(|(s, _)| aoww_types::cast::to_u16(s))
            .ok_or("no controlled noncapital coup state")?;
    Ok((ideology.into(), state))
}

/// Called for a successful actual operation before its frozen bill is removed.
/// Party popularity sets size; infiltrated service tokens add 0.15 to each
/// corresponding force share as in operation_coup_government.outcome_execute.
pub fn execute_intelligence_coup(host: &dyn IntelHost, w: &mut World, owner: CountryId, op: &RunningOperation) -> Option<u16> {
    if w.st.intel_data.operations.get(op.def as usize)?.id != "operation_coup_government" {
        return None;
    }
    let (&owner_ideo, &target_ideo) = (w.politics.ideology.get(owner.index())?, w.politics.ideology.get(op.target as usize)?);
    let saved = w.intel.preparation.bills.iter().find(|b| b.owner == owner && b.def == op.def && b.target == op.target);
    let mut ideology = saved.and_then(|b| b.coup_ideology.clone()).unwrap_or_else(|| party(owner_ideo).into());
    // Native exploit prevention substitutes the current sponsor party only
    // when the target has already adopted the saved coup party.
    if party(target_ideo) == ideology {
        ideology = party(owner_ideo).into();
    }
    if party(target_ideo) == ideology {
        return None;
    }
    let index = PARTIES.iter().position(|&id| id == ideology)?;
    let size = w.politics.popularity.get(op.target as usize)?.get(index)?.clamp(0.1, 1.0);
    let capital = w.capital.get(op.target as usize).and_then(|c| state_of_province(w, c.raw()));
    let mut states =
        w.st.states
            .iter()
            .enumerate()
            .filter(|(s, _)| w.state_owner.get(*s).is_some_and(|&o| o == op.target) && Some(*s) != capital)
            .map(|(s, state)| (aoww_types::cast::to_u16(s), state.id))
            .collect::<Vec<_>>();
    states.sort_by_key(|(_, id)| *id);
    let anchor = saved
        .and_then(|b| b.coup_state)
        .filter(|&s| {
            w.state_owner.get(s as usize).is_some_and(|&o| o == op.target)
                && state_holder(w, s as usize) == op.target
                && Some(s as usize) != capital
        })
        .or_else(|| states.iter().find(|(s, _)| state_holder(w, *s as usize) == op.target).map(|(s, _)| *s))?;
    if states.is_empty() {
        return None;
    }
    states.sort_by_key(|(s, id)| (*s != anchor, *id));
    let want = aoww_types::cast::f64_to_usize((w.state_owner.iter().filter(|&&c| c == op.target).count() as f64 * size).round())
        .clamp(1, states.len());
    let ids = states.iter().take(want).map(|(_, id)| id.to_string()).collect::<Vec<_>>().join(" ");
    let fraction = |token: &str| size + if has_operation_token(w, owner, op.target, token) { 0.15 } else { 0.0 };
    let anchor_id = w.st.states.get(anchor as usize)?.id;
    let text = format!(
        "ideology = {ideology} size = {size} capital = {anchor_id} states = {{ {ids} }} army_ratio = {} navy_ratio = {} air_ratio = {}",
        fraction("token_army"),
        fraction("token_navy"),
        fraction("token_airforce")
    );
    let script = Script::from_block(&parse(&text).0, &Default::default());
    let revolter = host.start_civil_war(w, op.target, &script)?;
    if let Some(vars) = w.script_vars.country_vars.get_mut(owner.index()) {
        *vars.entry("total_coups".into()).or_default() += 1.0;
    }
    Some(revolter)
}
