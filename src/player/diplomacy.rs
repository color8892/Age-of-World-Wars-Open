//! Player war-goal loop, using the same eligibility flags as the diplomacy UI.
use super::{Action, Query};
use crate::sim::CountryId;
use crate::sim::{Command, World, diplo};
use serde_json::{Value, json};

pub(super) fn target(w: &World, owner: u16, tag: &str) -> Result<u16, String> {
    w.st.tags
        .iter()
        .position(|t| t.eq_ignore_ascii_case(tag))
        .filter(|&c| c != owner as usize && w.alive.get(c).copied().unwrap_or(false))
        .map(|c| aoww_types::cast::to_u16(c))
        .ok_or_else(|| "target must be another living country".into())
}

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    Ok(match action {
        Action::DiplomacyJustify { target: tag } => {
            let target = target(w, owner, tag)?;
            aoww_core::country_ai::diplomacy_war::war_justification_check(w, CountryId(owner), target).map_err(str::to_owned)?;
            Command::Diplomacy(crate::sim::DiplomacyCommand::Justify { owner: CountryId(owner), target })
        }
        Action::DiplomacyCancelJustification => {
            if w.statecraft.war_goals.justifying.get(usize::from(owner)).is_none_or(Option::is_none) {
                return Err("no active justification".into());
            }
            Command::Diplomacy(crate::sim::DiplomacyCommand::CancelJustify { owner: CountryId(owner) })
        }
        Action::DiplomacyDeclareWar { target: tag } => {
            let target = target(w, owner, tag)?;
            aoww_core::country_ai::diplomacy_war::war_declaration_check(w, CountryId(owner), target).map_err(str::to_owned)?;
            Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar { owner: CountryId(owner), target })
        }
        _ => return Err("unsupported diplomacy action".into()),
    })
}

pub(super) fn peace_plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    let tag = match action {
        Action::PeaceDemand { defeated, .. }
        | Action::PeaceWithdraw { defeated, .. }
        | Action::PeaceSubmit { defeated }
        | Action::PeaceSkip { defeated }
        | Action::PeaceDone { defeated } => defeated,
        _ => return Err("unsupported peace action".into()),
    };
    let defeated = aoww_types::cast::to_u16(w.st.tags.iter().position(|t| t.eq_ignore_ascii_case(tag)).ok_or("unknown defeated country")?);
    let command = match action {
        Action::PeaceDemand { state, recipient, action, .. } => {
            let state = aoww_types::cast::to_u32(crate::query::client::state_index(w, *state).ok_or("unknown state id")?);
            let recipient = aoww_types::cast::to_u16(
                w.st.tags.iter().position(|t| t.eq_ignore_ascii_case(recipient)).ok_or("unknown recipient country")?,
            );
            let action = match action.as_str() {
                "take" => crate::sim::PeaceAction::Take,
                "puppet" => crate::sim::PeaceAction::Puppet,
                "liberate" => crate::sim::PeaceAction::Liberate,
                _ => return Err("peace action must be take, puppet or liberate".into()),
            };
            Command::Peace(crate::sim::PeaceCommand::PeaceDemand { owner: CountryId(owner), defeated, state, recipient, action })
        }
        Action::PeaceWithdraw { state, .. } => Command::Peace(crate::sim::PeaceCommand::PeaceWithdraw {
            owner: CountryId(owner),
            defeated,
            state: aoww_types::cast::to_u32(crate::query::client::state_index(w, *state).ok_or("unknown state id")?),
        }),
        Action::PeaceSubmit { .. } | Action::PeaceSkip { .. } => {
            if matches!(action, Action::PeaceSkip { .. })
                && w.war
                    .peace_pending
                    .iter()
                    .find(|p| p.defeated == defeated)
                    .is_some_and(|p| p.bids.iter().any(|b| b.bidder == owner && !b.settled && b.cost > 0.))
            {
                return Err("withdraw queued demands before skipping the turn".into());
            }
            Command::Peace(crate::sim::PeaceCommand::PeaceSubmit { owner: CountryId(owner), defeated })
        }
        Action::PeaceDone { .. } => Command::Peace(crate::sim::PeaceCommand::PeaceDone { owner: CountryId(owner), defeated }),
        _ => unreachable!(),
    };
    crate::query::client::peace_validate_command(&crate::query::RULES, w, &command)?;
    Ok(command)
}

pub(super) fn peace_query(w: &World, owner: u16) -> Vec<Value> {
    crate::query::presentation::peace_panel(&crate::query::RULES, w, owner).map(|p| {
        json!({"defeated": w.st.tags.get(usize::from(p.defeated)), "turn": p.turn, "remaining_days": p.remaining_days,
            "can_submit": p.submit_reason.is_none(), "can_skip": p.submit_reason.is_none() && !p.states.iter().any(|s|s.can_withdraw), "submit_reason": p.submit_reason,
            "can_finish": p.done_reason.is_none(), "finish_reason": p.done_reason,
            "participants": p.participants.iter().map(|x| json!({"country":x.country,"contribution":x.contribution,"allocation":x.allocation,"granted":x.granted,"spent":x.spent,"available":x.available,"submitted":x.submitted,"done":x.done})).collect::<Vec<_>>(),
            "states": p.states.iter().map(|s| json!({"state":s.state_id,"can_withdraw":s.can_withdraw,
                "demands":s.demands.iter().map(|d|json!({"recipient":d.recipient_tag,"action":format!("{:?}",d.action).to_lowercase(),"cost":d.cost,"available":d.reason.is_none(),"reason":d.reason})).collect::<Vec<_>>(),
                "bids":s.bids.iter().map(|b|json!({"bidder":b.bidder,"recipient":b.recipient,"action":format!("{:?}",b.action).to_lowercase(),"cost":b.cost,"contests":b.contests,"settled":b.settled})).collect::<Vec<_>>()
            })).collect::<Vec<_>>()})
    }).into_iter().collect()
}

pub(super) fn query(w: &World, owner: u16, q: &Query, matches: &impl Fn(&str) -> bool, label: &impl Fn(&str) -> String) -> Vec<Value> {
    w.st.tags
        .iter()
        .enumerate()
        .filter(|(c, t)| *c != owner as usize && w.alive.get(*c).copied().unwrap_or(false) && matches(t))
        .filter_map(|(c, tag)| {
            let flags = aoww_core::country_ai::diplomacy_war::diplo_status(w, CountryId(owner), aoww_types::cast::to_u16(c));
            let available = flags & (diplo::CAN_JUSTIFY | diplo::CAN_DECLARE) != 0;
            if q.available_only && !available {
                return None;
            }
            Some(json!({"country":tag,"name":label(tag),"at_war":flags & diplo::WAR != 0,
                "allied":flags & diplo::ALLY != 0,"war_goal":flags & diplo::WARGOAL != 0,
                "truce":flags & diplo::TRUCE != 0,"can_justify":flags & diplo::CAN_JUSTIFY != 0,
                "can_declare_war":flags & diplo::CAN_DECLARE != 0,"available":available,
                "justify_reason":aoww_core::country_ai::diplomacy_war::war_justification_check(w, CountryId(owner),aoww_types::cast::to_u16(c)).err(),
                "declare_reason":aoww_core::country_ai::diplomacy_war::war_declaration_check(w, CountryId(owner),aoww_types::cast::to_u16(c)).err(),
                "truce_until_day":crate::query::client::active_truce_until(w,owner,aoww_types::cast::to_u16(c)),
                "call_to_arms":w.wars.enemies(owner).map(|enemy|json!({"enemy":w.st.tags.get(usize::from(enemy)),
                    "available":aoww_core::country_ai::diplomacy_war::call_ally_check(w, CountryId(owner),aoww_types::cast::to_u16(c),enemy).is_ok(),
                    "reason":aoww_core::country_ai::diplomacy_war::call_ally_check(w, CountryId(owner),aoww_types::cast::to_u16(c),enemy).err()})).collect::<Vec<_>>(),
                "justification_ready_day":w.statecraft.war_goals.justifying.get(usize::from(owner)).and_then(|j| j.as_ref()).filter(|(t,_)| *t == aoww_types::cast::to_u16(c)).map(|(_,d)|d),
                "non_aggression_until":aoww_core::diplomacy::non_aggression_until(w, owner,aoww_types::cast::to_u16(c))}))
        })
        .collect()
}

/// The same occupation identity, law scopes and template admission as GUI.
/// A country may remain occupied after annexation, so do not filter on alive.
pub(super) fn occupation_query(w: &World, owner: u16) -> Vec<Value> {
    let panel = crate::query::government::live_occupation_panel(w, owner);
    let options = |target| {
        crate::query::state_details::occupation_options(&crate::query::RULES, w, owner, target).map(|o| {
            json!({"laws":o.laws.iter().map(|l|json!({"law":l.index,"id":l.name_key,"selected":l.selected,
            "available":l.error.is_none(),"reason":l.error})).collect::<Vec<_>>(),
            "templates":o.templates.iter().map(|t|json!({"index":t.index,"expected_template_id":t.template_id,
                "name":t.name,"selected":t.selected,"available":t.error.is_none(),"reason":t.error})).collect::<Vec<_>>()})
        })
    };
    let mut rows = vec![json!({"kind":"defaults","law":panel.default_law_key,"garrison_template":panel.template_name,
        "garrison_coverage_per_mille":panel.garrison_coverage,"options":options(None)})];
    rows.extend(panel.entries.into_iter().map(|entry| {
        json!({"kind":"country",
        "country":entry.appearance.original_tag,"law":entry.law_key,"options":options(Some(entry.appearance.country)),
        "states":entry.states.iter().map(|s|json!({"state":s.id,"compliance_hundredths":s.compliance,
            "resistance_hundredths":s.resistance,"resistance_target_hundredths":s.resistance_target,
            "garrison_coverage_per_mille":s.garrison_coverage})).collect::<Vec<_>>()})
    }));
    rows
}
