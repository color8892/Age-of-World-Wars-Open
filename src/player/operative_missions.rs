//! JSON clients use the same mission drafts and command gates as the GUI.
use super::*;
use crate::query::operative_missions::OperativeMissionQueries;

const MISSIONS: [&str; 4] = ["counter_intelligence", "control_trade", "diplomatic_pressure", "boost_ideology"];
fn native_state(w: &World, state: Option<u16>) -> Option<u32> {
    state.and_then(|s| crate::query::client::state_inspection(w, s as usize)).map(|s| s.id)
}
pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    let q = OperativeMissionQueries::new(w, owner);
    match action {
        Action::OperativeMissionAssign { slot, mission, target, state } => {
            let kind = aoww_types::cast::to_u8(MISSIONS.iter().position(|&id| id == mission).ok_or("unknown operative mission")?);
            let target = match target {
                Some(tag) => {
                    w.st.tags.iter().position(|t| t == tag).map(|c| aoww_types::cast::to_u16(c)).ok_or("unknown mission target")?
                }
                None if kind == 0 => owner,
                None => return Err("foreign mission requires a target country".into()),
            };
            if kind == 0 && (target != owner || state.is_some()) {
                return Err("counter intelligence requires own country without a state".into());
            }
            let mut draft = q.open(*slot, Some(target));
            draft.mission = kind;
            draft.target = Some(target);
            draft.state = if kind == 0 { None } else { q.anchors(target).first().map(|a| a.state) };
            if let Some(id) = state {
                let index = crate::query::client::state_index(w, *id).ok_or("unknown native mission state")?;
                q.choose_anchor(&mut draft, aoww_types::cast::to_u16(index))?;
            }
            q.plan(&draft)
        }
        Action::OperativeMissionRecall { slot } => q.recall(*slot),
        _ => Err("unsupported operative mission action".into()),
    }
}

pub(super) fn query(w: &World, owner: u16, query: &Query) -> Result<Vec<Value>, String> {
    let q = OperativeMissionQueries::new(w, owner);
    if query.target.is_some_and(|c| c as usize >= w.st.n_countries) {
        return Err("unknown mission query target".into());
    }
    match query.topic.as_str() {
        "operative_missions" => q
            .assignments()
            .into_iter()
            .filter(|p| query.target.is_none_or(|c| c == p.target as u32))
            .map(|p| {
                let draft = q.open(p.slot, Some(p.target));
                let preview = q.preview(&draft).ok_or("operative mission preview unavailable")?;
                Ok(json!({"slot":p.slot,"identity":p.identity,"mission":p.key,"target":w.st.tags.get(usize::from(p.target)),
                "state":native_state(w,p.state),"active":p.active,"available":preview.can_recall,
                "can_recall":preview.can_recall,"daily_effect":preview.daily_first,"daily_tension_reduction":preview.daily_second,
                "detection_chance":preview.detection_chance,"target_defense":preview.target_defense,
                "trade_influence":preview.trade_influence,"diplomatic_acceptance":preview.diplomatic_acceptance,
                "diplomatic_tension_reduction":preview.diplomatic_tension_reduction,"network_coverage":preview.network_coverage}))
            })
            .collect::<Result<Vec<_>, String>>(),
        "operative_mission_choices" => {
            let snap = crate::query::take_snapshot(&crate::query::RULES, w);
            let panel = crate::query::government::intelligence_panel(&crate::query::RULES, w, &snap, owner, None);
            let mut rows = Vec::new();
            for op in panel.operatives {
                for (kind, mission) in MISSIONS.iter().enumerate() {
                    let mut draft = q.open(op.slot, query.target.and_then(|c| u16::try_from(c).ok()));
                    if let Some(target) = query.target {
                        q.choose_target(&mut draft, aoww_types::cast::to_u16(target))?;
                    }
                    q.choose_mission(&mut draft, aoww_types::cast::to_u8(kind))?;
                    let Some(preview) = q.preview(&draft) else { continue };
                    rows.push(json!({"slot":op.slot,"mission":mission,"target":preview.target.as_ref().map(|t|&t.original_tag),
                        "state":native_state(w,draft.state),"available":preview.blocker.is_none(),"reason":preview.blocker,
                        "daily_effect":preview.daily_first,"daily_tension_reduction":preview.daily_second,
                        "detection_chance":preview.detection_chance,"target_defense":preview.target_defense,
                        "network_coverage":preview.network_coverage}));
                }
            }
            Ok(rows)
        }
        _ => Err("unknown operative mission query".into()),
    }
}

#[cfg(test)]
#[path = "operative_missions_unit_tests.rs"]
mod tests;
