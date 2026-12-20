//! Player and AI commands: politics, focuses, laws, research and decisions.
//! Routed here from `World::apply_command`.

use super::command_error::CommandError;
use super::{Command, ConscriptionLaw, CountryCommand, Path, TargetedFeedback, World};
use crate::script::bypass_focus;
use crate::script::event_dispatch::choose_option;
use crate::script::event_sources::player_event_source;
use crate::script::event_sources::pop_event_source;
use crate::script::territory::annex_staged;
use crate::sim::CountryId;
use crate::sim::air_navy::cancel_focus;
use crate::sim::air_navy::set_grand_doctrine;
use crate::sim::branch_doctrine_mastery::use_doctrine_mastery_bank;
use crate::sim::decision_lifecycle::complete_selectable_mission;
use crate::sim::doctrine_progress::set_sub_doctrine;
use crate::sim::exile::grant_exile_army_leader;
use crate::sim::leaders::leader_stats;
use crate::sim::lend_lease::set_game_rule;
use crate::sim::mio::cancel_research_with_mio;
use crate::sim::mio::change_research_mio;
use crate::sim::mio::start_research_with_mio;
use crate::sim::navy_leader_recruit::recruit_navy_leader;
use crate::sim::unit_medals::award_unit_medal;
use crate::sim::world_commands::apply_statecraft_reporting;
use crate::sim::world_commands::set_conscription_law;
use crate::sim::world_country::annex_subject_cost;
use crate::sim::world_country::army_leader_cost;
use crate::sim::world_country::promote_leader_cost;
use crate::sim::world_country::set_advisor;
use crate::sim::world_decisions::take_decision;

/// Voluntary changes use the same eligibility and payment for players and AI.
/// Scripted grants still use set_conscription_law directly.
pub(super) fn enact_conscription(w: &mut World, owner: CountryId, law: ConscriptionLaw) -> bool {
    try_enact_conscription(w, owner, law).is_ok()
}

pub fn check_conscription(w: &World, owner: CountryId, law: ConscriptionLaw) -> Result<(), CommandError> {
    let c = owner.index();
    if c >= w.st.n_countries || w.alive.get(c) != Some(&true) {
        return Err(CommandError::InvalidOwner(owner));
    }
    if w.countries.country_mods.get(c).is_some_and(|m| m.disabled_ideas > 0.0) {
        return Err(CommandError::Forbidden("ideas, laws and advisors cannot be changed by hand"));
    }
    let current = w.pools.conscription_law.get(c).ok_or(CommandError::InvalidOwner(owner))?;
    if *current == law {
        return Err(CommandError::Conflict("conscription rejected: law already active"));
    }
    let cost = w.st.defines.conscription_upgrade_cost_pp;
    if cost < 0 {
        return Err(CommandError::Invalid("conscription rejected: negative cost"));
    }
    let pp = *w.politics.political_power.get(c).ok_or(CommandError::InvalidOwner(owner))?;
    if pp < cost {
        return Err(CommandError::insufficient(format!(
            "conscription rejected: requires {:.2} political power, available {:.2}",
            f64::from(cost) / 100.0,
            f64::from(pp) / 100.0
        )));
    }
    let at_war = w.wars.any(owner.raw());
    let minimum = match law {
        ConscriptionLaw::ExtensiveConscription if !at_war => 200,
        ConscriptionLaw::ServiceByRequirement => 600,
        ConscriptionLaw::AllAdultsServe => 700,
        ConscriptionLaw::ScrapingTheBarrel => 850,
        _ => return Ok(()),
    };
    if !at_war && law != ConscriptionLaw::ExtensiveConscription {
        return Err(CommandError::Forbidden("conscription rejected: requires being at war"));
    }
    let support = super::world_country::war_support_eff(w, owner.raw());
    if support < minimum {
        return Err(CommandError::forbidden(format!(
            "conscription rejected: requires {}% war support, current {:.1}%",
            minimum / 10,
            f64::from(support) / 10.0
        )));
    }
    Ok(())
}

fn try_enact_conscription(w: &mut World, owner: CountryId, law: ConscriptionLaw) -> Result<(), CommandError> {
    check_conscription(w, owner, law)?;
    if !set_conscription_law(w, owner, law) {
        return Err(CommandError::Forbidden("conscription rejected: law unavailable"));
    }
    *w.politics.political_power.get_mut(owner.index()).ok_or(CommandError::InvalidOwner(owner))? -=
        w.st.defines.conscription_upgrade_cost_pp;
    if let Some(def) = w.st.idea_data.ideas.get(law.id()).filter(|d| d.law) {
        let old: Vec<_> = w
            .politics
            .ideas
            .get(owner.index())
            .into_iter()
            .flatten()
            .filter(|id| {
                id.as_str() != law.id() && w.st.idea_data.ideas.get(id.as_str()).is_some_and(|d| d.law && d.category == def.category)
            })
            .cloned()
            .collect();
        for id in old {
            crate::sim::idea_lifecycle::revoke_idea(w, owner.raw(), &id);
        }
        crate::sim::idea_lifecycle::grant_idea(w, owner.raw(), law.id());
    }
    Ok(())
}

pub(super) fn apply_country(w: &mut World, cmd: &CountryCommand) -> Result<(), CommandError> {
    match cmd {
        CountryCommand::ManualFocus { owner } => {
            if let Some(slot) = w.focus.manual.get_mut(owner.index()) {
                *slot = true;
            }
        }
        CountryCommand::SetPreferredTactic { owner, tactic } => {
            if w.alive.get(owner.index()) != Some(&true) {
                return Err(CommandError::InvalidOwner(*owner));
            }
            let c = owner.index();
            if c >= w.st.n_countries {
                return Err(CommandError::InvalidOwner(*owner));
            }
            if !super::land_tactics::unlocked_tactics(w, (*owner).raw()).contains(tactic)
                || super::land_tactics::UNPREFERABLE_TACTICS.contains(&tactic.as_str())
            {
                return Err(CommandError::Invalid("the tactic is not unlocked or cannot be preferred"));
            }
            if w.army_command.preferred_tactics.iter().any(|p| p.country == *owner && &p.tactic == tactic) {
                return Err(CommandError::Invalid("the tactic is already preferred"));
            }
            let cost = crate::sim::world_country::preferred_tactic_cost(w, *owner);
            let Some(cp) = w.experience.command_power.get_mut(c) else {
                return Err(CommandError::InvalidOwner(*owner));
            };
            if *cp < cost {
                return Err(CommandError::Insufficient("command power"));
            }
            *cp -= cost;
            w.army_command.preferred_tactics.retain(|p| p.country != *owner);
            w.army_command.preferred_tactics.push(super::land_tactics::PreferredTactic { country: (*owner).raw(), tactic: tactic.clone() });
            w.army_command.preferred_tactics.sort_by_key(|p| p.country);
        }
        CountryCommand::AnnexSubject { owner, subject } => {
            if w.alive.get(owner.index()) != Some(&true) {
                return Err(CommandError::InvalidOwner(*owner));
            }
            let (c, s) = (owner.index(), *subject as usize);
            if w.diplomacy.subjects.overlord.get(s).copied().flatten() != Some((*owner).raw()) || w.alive.get(s) != Some(&true) {
                return Err(CommandError::NotFound("subject of the country"));
            }
            if w.diplomacy.subjects.autonomy_freedom.get(s).copied().unwrap_or(1) != 0 {
                return Err(CommandError::Invalid("the subject still has autonomy"));
            }
            let cost = annex_subject_cost(w, CountryId((*owner).raw()));
            let Some(pp) = w.politics.political_power.get_mut(c) else {
                return Err(CommandError::InvalidOwner(*owner));
            };
            if *pp < cost {
                return Err(CommandError::Insufficient("political power"));
            }
            let mut staged = w.clone();
            *staged.politics.political_power.get_mut(c).ok_or(CommandError::InvalidOwner(*owner))? -= cost;
            if !annex_staged(&mut staged, owner.raw(), *subject) {
                return Err(CommandError::Forbidden("subject annexation failed"));
            }
            *w = staged;
        }
        CountryCommand::RecruitNavyLeader { owner } => {
            recruit_navy_leader(w, CountryId((*owner).raw()))?;
        }
        CountryCommand::AwardMedal { owner, division, medal } => {
            award_unit_medal(w, CountryId((*owner).raw()), *division, *medal as usize)?;
        }
        CountryCommand::RecruitLeader { owner } => {
            let c = owner.index();
            if w.alive.get(c) != Some(&true) || w.people.characters.get(c).is_none() {
                return Err(CommandError::InvalidOwner(*owner));
            }
            let cost = army_leader_cost(w, CountryId((*owner).raw()), super::world_country::LEADER_RECRUIT_PP);
            let Some(pp) = w.politics.political_power.get_mut(c) else {
                return Err(CommandError::InvalidOwner(*owner));
            };
            if *pp < cost {
                return Err(CommandError::Insufficient("political power"));
            }
            *pp -= cost;
            grant_exile_army_leader(w, owner.raw(), owner.raw());
        }
        CountryCommand::PromoteLeader { owner, character } => {
            if w.alive.get(owner.index()) != Some(&true) {
                return Err(CommandError::InvalidOwner(*owner));
            }
            let c = owner.index();
            let id = w.people.character_data.characters.get(*character as usize).map(|ch| ch.id.clone());
            if w.people.characters.get(c).is_none_or(|set| id.is_none_or(|id| !set.contains(&id))) {
                return Err(CommandError::NotFound("army leader of the country"));
            }
            if leader_stats(w, *character).is_none()
                || w.people
                    .character_data
                    .characters
                    .get(*character as usize)
                    .and_then(|ch| ch.leader.as_ref())
                    .is_some_and(|l| l.is_field_marshal())
            {
                return Err(CommandError::Invalid("not a corps commander"));
            }
            let cost = promote_leader_cost(w, CountryId((*owner).raw()));
            if w.politics.political_power.get(c).copied().unwrap_or(0) < cost {
                return Err(CommandError::Insufficient("political power"));
            }
            if !crate::sim::leaders::set_leader_role(w, *character, 2) {
                return Err(CommandError::Invalid("cannot promote this leader"));
            }
            if let Some(pp) = w.politics.political_power.get_mut(c) {
                *pp -= cost;
            }
            // `field_officer_promotion_penalty`: the divisions of the armies the new marshal led lose that
            // share of their experience.
            let penalty = f64::from(w.countries.country_mods.get(c).map_or(0.0, |m| m.field_officer_promotion_penalty)).clamp(0.0, 1.0);
            if penalty > 0.0 {
                let led: Vec<u16> = w
                    .army_command
                    .armies
                    .iter()
                    .filter(|a| a.general == Some(*character))
                    .map(|a| aoww_types::cast::to_u16(a.id))
                    .collect();
                for d in w.divisions.iter_mut().filter(|d| d.owner == *owner && led.contains(&d.army)) {
                    d.exp = aoww_types::cast::f64_to_u16((f64::from(d.exp) * (1.0 - penalty)).round());
                }
            }
        }
        CountryCommand::SetGameRule { rule, option } => {
            set_game_rule(w, rule, option);
        }
        CountryCommand::EventChoice { owner, option } => {
            let _state_scope = crate::script::OnActionStateContext::enter(w, player_event_source(w, CountryId((*owner).raw())));
            let Some(&(e, from)) = w.event_queue.player_events.get(owner.index()).and_then(|q| q.front()) else {
                return Err(CommandError::not_found("pending event"));
            };
            if !crate::script::event_dispatch::event_choices(w, e, (*owner).raw(), from).contains(option) {
                return Err(CommandError::invalid("invalid event option"));
            }
            if let Some(q) = w.event_queue.player_events.get_mut(owner.index()) {
                q.pop_front();
            }
            pop_event_source(w, crate::script::event_sources::PLAYER, CountryId((*owner).raw()), 0);
            choose_option(w, e, (*owner).raw(), from, *option as usize);
        }
        CountryCommand::StartFocus { owner, focus } => {
            if w.alive.get(owner.index()) != Some(&true) {
                return Err(CommandError::InvalidOwner(*owner));
            }
            if !crate::sim::world_technology::focus_available(w, *owner, *focus) {
                return Err(CommandError::forbidden("focus is not available"));
            }
            if let Some(slot) = w.focus.manual.get_mut(owner.index()) {
                *slot = true;
            }
            if let Some(slot) = w.focus.current.get_mut(owner.index()) {
                *slot = Some((*focus, 0));
            }
            if let Some(ti) = w.focus.tree.get(owner.index()).copied().flatten() {
                let se = w.st.focus.trees.get(ti).and_then(|t| t.focuses.get(*focus as usize)).and_then(|f| f.select_effect.clone());
                if let Some(se) = se {
                    crate::script::effect_dispatch::run_effects(w, &se, (*owner).raw());
                }
            }
        }
        CountryCommand::BypassFocus { owner, focus } => {
            bypass_focus(w, *owner, *focus)?;
        }
        CountryCommand::CancelFocus { owner } => cancel_focus(w, CountryId((*owner).raw())),
        CountryCommand::SetGrandDoctrine { owner, doctrine } => {
            set_grand_doctrine(w, CountryId((*owner).raw()), doctrine);
        }
        CountryCommand::SetSubDoctrine { owner, track, doctrine } => {
            set_sub_doctrine(w, *owner, track, doctrine, true)?;
        }
        CountryCommand::UseDoctrineMasteryBank { owner, track, amount } => {
            use_doctrine_mastery_bank(w, *owner, track, *amount)?;
        }
        CountryCommand::Conscription { owner, law } => {
            try_enact_conscription(w, *owner, *law)?;
        }
        CountryCommand::Research { owner, slot, tech } => {
            start_research_with_mio(w, CountryId((*owner).raw()), *slot, *tech, None);
        }
        CountryCommand::ResearchWithMio { owner, slot, tech, organization } => {
            let Some(m) = crate::sim::mio::mio_of(w, aoww_types::CountryId((*owner).raw()), organization) else {
                return Err(CommandError::NotFound("research organization"));
            };
            start_research_with_mio(w, CountryId((*owner).raw()), *slot, *tech, Some(m));
        }
        CountryCommand::ChangeResearchMio { owner, slot, tech, organization } => {
            let mio = match organization {
                Some(token) => {
                    let Some(m) = crate::sim::mio::mio_of(w, aoww_types::CountryId((*owner).raw()), token) else {
                        return Err(CommandError::NotFound("research organization"));
                    };
                    Some(m)
                }
                None => None,
            };
            change_research_mio(w, CountryId((*owner).raw()), *slot, *tech, mio);
        }
        CountryCommand::SetAdvisor { owner, character, advisor, seat } => {
            if w.countries.country_mods.get(owner.index()).is_some_and(|m| m.disabled_ideas > 0.0) {
                return Err(CommandError::Forbidden("ideas, laws and advisors cannot be changed by hand"));
            }
            if let Some(reason) = super::world_country::advisor_error(w, *owner, *character, *advisor, *seat) {
                return Err(CommandError::Forbidden(reason));
            }
            set_advisor(w, *owner, *character, *advisor, *seat)
        }
        CountryCommand::CancelResearch { owner, slot } => {
            cancel_research_with_mio(w, CountryId((*owner).raw()), *slot);
        }
        CountryCommand::TakeDecision { owner, decision } => take_decision(w, CountryId((*owner).raw()), *decision),
        CountryCommand::TakeTargetedDecision { .. } | CountryCommand::CompleteTargetedMission { .. } => {
            match crate::sim::targeted_decision_frontend::apply_targeted_command(w, &Command::Country(cmd.clone())) {
                Some((_, TargetedFeedback::Started(_) | TargetedFeedback::Completed | TargetedFeedback::PartiallyApplied)) => {}
                Some((_, TargetedFeedback::Rejected)) => return Err(CommandError::Forbidden("targeted decision or mission rejected")),
                Some((_, TargetedFeedback::Unknown)) => {
                    return Err(CommandError::Forbidden("targeted decision or mission is unresolved"));
                }
                None => return Err(CommandError::WrongDomain("targeted decision")),
            }
        }
        CountryCommand::CompleteMission { owner, mission } => {
            complete_selectable_mission(w, CountryId((*owner).raw()), *mission)?;
        }
        CountryCommand::SetHumanCountry { owner } => {
            if owner.index() < w.st.n_countries {
                w.session.human_country = Some(owner.raw());
            } else {
                return Err(CommandError::InvalidOwner(*owner));
            }
        }
        CountryCommand::SaveGame { path } => {
            crate::sim::save_state::save_to(w, Path::new(path)).map_err(|error| CommandError::io(error.to_string()))?;
            crate::status_message(format_args!("已保存到 {path}"));
        }
        CountryCommand::SetLaw { owner, .. } if w.countries.country_mods.get(owner.index()).is_some_and(|m| m.disabled_ideas > 0.0) => {
            return Err(CommandError::Forbidden("ideas, laws and advisors cannot be changed by hand"));
        }
        CountryCommand::ScorchedEarth { .. } | CountryCommand::SetLaw { .. } | CountryCommand::SetOccupationLaw { .. } => {
            apply_statecraft_reporting(w, &Command::Country(cmd.clone()))?;
        }
    }
    Ok(())
}
