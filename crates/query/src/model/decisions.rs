//! Decision list layout and selections over a frozen snapshot.
use crate::view::{Snapshot, government::DecisionRow};
use aoww_world::World;
use std::{cmp::Reverse, collections::HashMap};

pub fn decision_rows(snap: &Snapshot, data: &aoww_data::decisions::DecisionData) -> Vec<DecisionRow> {
    let mut groups = std::collections::BTreeMap::<u16, Vec<DecisionRow>>::new();
    for &(d, status, days) in &snap.decisions {
        if let Some(def) = data.decisions.get(d as usize) {
            groups.entry(def.category).or_default().push(DecisionRow::Item(d, status, days));
        }
    }
    for &(m, days, eligibility) in &snap.selectable_missions {
        if let Some(def) = data.missions.get(m as usize) {
            groups.entry(def.category).or_default().push(DecisionRow::Mission(m, days, eligibility));
        }
    }
    if !snap.targeted_active.is_empty() || !snap.targeted_offers.is_empty() {
        // Active rows select the first matching ID. Offers also appear under
        // duplicate IDs if other entries already opened those categories.
        let mut first = HashMap::new();
        for (i, cat) in data.categories.iter().enumerate() {
            first.entry(cat.id.as_str()).or_insert(i);
        }
        for (i, t) in snap.targeted_active.iter().enumerate() {
            if let Some(&c) = first.get(t.category.as_str()) {
                groups.entry(aoww_types::cast::to_u16(c)).or_default().push(DecisionRow::Targeted(i));
            }
        }
        let mut offers = HashMap::<_, Vec<_>>::new();
        for (i, t) in snap.targeted_offers.iter().enumerate() {
            if let Some(&c) = first.get(t.category.as_str()) {
                groups.entry(aoww_types::cast::to_u16(c)).or_default();
                offers.entry(t.category.as_str()).or_default().push(DecisionRow::Offer(i));
            }
        }
        for (&c, rows) in &mut groups {
            if let Some(matching) = data.categories.get(c as usize).and_then(|cat| offers.get(cat.id.as_str())) {
                rows.extend_from_slice(matching);
            }
        }
    }
    let mut ordered: Vec<_> =
        groups.into_iter().filter_map(|(c, rows)| Some((Reverse(data.categories.get(c as usize)?.priority), c, rows))).collect();
    ordered.sort_unstable_by_key(|&(priority, c, _)| (priority, c));
    let mut out = Vec::with_capacity(ordered.iter().map(|(_, _, rows)| rows.len() + 2).sum());
    for (_, c, mut rows) in ordered {
        out.push(DecisionRow::Header(c));
        out.append(&mut rows);
        out.push(DecisionRow::End);
    }
    out
}
pub fn offer_status(offer: &aoww_sim_politics::targeted_decision_frontend::TargetedOffer) -> &'static str {
    use aoww_sim_politics::targeted_decision_runtime::{TargetedIssue as I, TargetedVerdict as V};
    if offer.target.is_none() {
        return "ENGINE_TARGETED_NO_TARGET";
    }
    if offer.verdict == V::Allowed {
        return "ENGINE_TARGETED_READY";
    }
    if offer.issues.contains(&I::AlreadyActive) {
        return "ENGINE_TARGETED_ACTIVE";
    }
    if offer.issues.iter().any(|i| matches!(i, I::CooldownActive { .. })) {
        return "ENGINE_TARGETED_COOLING";
    }
    if offer.issues.contains(&I::InsufficientPower) {
        return "ENGINE_TARGETED_NO_POWER";
    }
    if offer.verdict == V::Unknown {
        return "ENGINE_TARGETED_UNKNOWN";
    }
    "ENGINE_TARGETED_REJECTED"
}

pub fn targeted_launch_selection(snap: &Snapshot, index: usize) -> Result<(String, String, aoww_types::TargetId), &'static str> {
    match snap.targeted_offers.get(index) {
        Some(t) if t.verdict == aoww_sim_politics::targeted_decision_runtime::TargetedVerdict::Allowed => match t.target {
            Some(target) => Ok((t.category.clone(), t.decision.clone(), target)),
            None => Err("ENGINE_TARGETED_REJECTED"),
        },
        Some(t) => Err(offer_status(t)),
        None => Err("ENGINE_TARGETED_REJECTED"),
    }
}

pub fn mission_selection(snap: &Snapshot, mission: u16) -> Result<u16, aoww_sim_politics::decision_lifecycle::MissionCompletionError> {
    snap.selectable_missions
        .iter()
        .find(|x| x.0 == mission)
        .map_or(Err(aoww_sim_politics::decision_lifecycle::MissionCompletionError::NotActive), |x| x.2.map(|()| mission))
}

pub fn targeted_completion_selection(
    snap: &Snapshot,
    index: usize,
) -> Option<Result<(String, String, aoww_types::TargetId), aoww_types::TargetedMissionError>> {
    let t = snap.targeted_active.get(index)?;
    Some(match &t.completion {
        Some(Ok(())) => Ok((t.category.clone(), t.decision.clone(), t.target)),
        Some(Err(e)) => Err(e.clone()),
        None => Err(aoww_types::TargetedMissionError::NotSelectable),
    })
}

pub fn offer_cooldown_left(offer: &aoww_sim_politics::targeted_decision_frontend::TargetedOffer) -> Option<u32> {
    use aoww_sim_politics::targeted_decision_runtime::TargetedIssue;
    offer.issues.iter().find_map(|issue| match issue {
        TargetedIssue::CooldownActive { end_day } => Some(end_day.saturating_sub(offer.day)),
        _ => None,
    })
}

pub fn decision_max_scroll(snap: &Snapshot, catalog: &aoww_data::decisions::DecisionData) -> usize {
    decision_rows(snap, catalog).len().saturating_sub(2)
}

pub fn decision_scroll_limit(w: &World, snap: &Snapshot) -> usize {
    decision_max_scroll(snap, &w.st.decision_data)
}
#[cfg(test)]
#[path = "decisions_tests.rs"]
mod tests;
