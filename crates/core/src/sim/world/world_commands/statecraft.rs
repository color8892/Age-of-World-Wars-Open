use super::{apply_checked_and_reconcile, set_conscription_law};
use crate::script::note_reward_failure;
use crate::script::territory::release_country;
use crate::sim::ai_airborne::prune_ai_airborne;
use crate::sim::ai_naval::prune_ai_naval_staging;
use crate::sim::air_navy::set_grand_doctrine;
use crate::sim::airborne_flight::cancel_airborne_flight;
use crate::sim::army_abilities::reconcile_army_abilities;
use crate::sim::attache::recall_attache;
use crate::sim::bombing_budget::reconcile_bombing_damage;
use crate::sim::decision_lifecycle::complete_selectable_mission;
use crate::sim::doctrine_progress::set_sub_doctrine;
use crate::sim::exile::exile_equipment_gap;
use crate::sim::exile::send_to_exile;
use crate::sim::faction_theaters::reconcile_faction_theaters;
use crate::sim::intelligence_coordination::reconcile_intelligence_coordination;
use crate::sim::market::buy_from_market;
use crate::sim::market::cancel_purchase;
use crate::sim::market::set_embargo;
use crate::sim::market::set_market_offer;
use crate::sim::market_models::buy_pool_from_market;
use crate::sim::market_models::set_market_pool_offer;
use crate::sim::military_spirits::set_military_spirit;
use crate::sim::mio::assign_mio;
use crate::sim::missiles::reconcile_missile_launchers;
use crate::sim::naval_assessment::prune_naval_strength_observations;
use crate::sim::naval_invasion::create_naval_invasion;
use crate::sim::naval_invasion::execute_naval_invasion;
use crate::sim::non_aggression::break_non_aggression;
use crate::sim::paradrop::designate_airborne_transports;
use crate::sim::paradrop::drop_division;
use crate::sim::relations::start_improving_relations;
use crate::sim::relations::stop_improving_relations;
use crate::sim::state_recruitment::recruitment_source_signature;
use crate::sim::world_army::plan_orders;
use crate::sim::world_autonomy::set_subject_autonomy;
use crate::sim::world_decisions::take_decision;
use crate::sim::{
    CipherAction, Command, CommandError, ConscriptionLaw, CountryId, KINDS, NONE, TargetedFeedback, World, command_error_intel,
    decision_state,
};

/// Player administration commands (hub motorization, agency creation and upgrades,
/// ciphers, advisors) refuse with the core reason, including a request that would
/// leave the saved state unchanged, and otherwise apply through `apply_commands`.
/// This replaces the copy-and-hash preview the player layer used for them.
pub(crate) fn try_apply_administration_command(w: &mut World, command: &Command) -> Result<(), CommandError> {
    match command {
        Command::Economy(crate::sim::EconomyCommand::SetHubMotorization { owner: CountryId(owner), province, level }) => {
            crate::sim::hub_trucks::hub_motorization_check(w, CountryId(*owner), *province, *level)?;
            let p = *province as usize;
            let current = if w.logistics.hub_motorization_owner.get(p).copied() == Some(*owner) {
                w.logistics.hub_motorization.get(p).copied().unwrap_or(0)
            } else {
                0
            };
            if current == *level {
                return Err(CommandError::Conflict("hub is already at the requested motorization"));
            }
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::CreateAgency { owner: CountryId(owner) }) => {
            crate::sim::cmd_intelligence::can_create_agency(w, CountryId(*owner))?
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(owner), upgrade }) => {
            crate::sim::cmd_intelligence::can_upgrade_agency(w, CountryId(*owner), *upgrade)?
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::Cipher { owner: CountryId(owner), target, action }) => {
            crate::sim::cryptology::can_cipher_command(w, CountryId(*owner), *target, action.as_str())?;
            let progress =
                w.people.agency.get(*owner as usize).and_then(Option::as_ref).and_then(|a| a.ciphers.iter().find(|p| p.target == *target));
            match (action, progress) {
                (CipherAction::Start, Some(p)) if p.working => return Err(CommandError::Conflict("cipher is already being worked on")),
                (CipherAction::Start, _) => {}
                (CipherAction::Stop | CipherAction::Activate, None) => {
                    return Err(CommandError::Conflict("no cipher progress for this country"));
                }
                (CipherAction::Stop, Some(p)) if !p.working => {
                    return Err(CommandError::Conflict("cipher is not being worked on"));
                }
                (CipherAction::Stop, Some(_)) => {}
                (CipherAction::Activate, Some(p)) => {
                    if p.active_days > 0 || p.points < crate::sim::cryptology::cipher_strength(w, *target).saturating_mul(2) {
                        return Err(CommandError::Invalid("cipher must be fully broken and not already active"));
                    }
                    if w.st.defines.crypto_active_days == 0 && !p.working {
                        return Err(CommandError::Conflict("cipher activation would change nothing"));
                    }
                }
            }
        }
        Command::Country(crate::sim::CountryCommand::SetAdvisor { owner: CountryId(owner), character, advisor, seat }) => {
            if let Some(reason) = crate::sim::world_country::advisor_error(w, CountryId(*owner), *character, *advisor, *seat) {
                return Err(command_error_intel::advisor_refusal(reason));
            }
        }
        _ => return Err(CommandError::WrongDomain("administration")),
    }
    apply_checked_and_reconcile(w, command)?;
    Ok(())
}

/// Player intelligence commands (coordination settings, operatives, operations and
/// agency cancellations), with the same contract as `try_apply_administration_command`.
pub(crate) fn try_apply_intelligence_command(w: &mut World, command: &Command) -> Result<(), CommandError> {
    match command {
        Command::Operations(crate::sim::OperationsCommand::SetSpymaster { owner: CountryId(owner), country }) => {
            crate::sim::intelligence_coordination::can_set_spymaster(w, CountryId(*owner), CountryId(*country))?
        }
        Command::Operations(crate::sim::OperationsCommand::SetAgencyEmblem { owner: CountryId(owner), picture }) => {
            crate::sim::intelligence_coordination::can_set_agency_emblem(w, CountryId(*owner), picture)?;
            if w.intel.coordination.countries.get(*owner as usize).is_some_and(|r| r.emblem.as_deref() == Some(picture.as_str())) {
                return Err(CommandError::Conflict("agency already uses this emblem"));
            }
        }
        Command::Operations(crate::sim::OperationsCommand::SetPlanSharing { owner: CountryId(owner), enabled }) => {
            crate::sim::intelligence_coordination::can_set_plan_sharing(w, CountryId(*owner), *enabled)?;
            let shared_with = if *enabled { w.diplomacy.factions.leader.get(*owner as usize).copied().flatten() } else { None };
            if w.intel
                .coordination
                .countries
                .get(*owner as usize)
                .is_some_and(|r| r.share_plans == *enabled && r.shared_with == shared_with)
            {
                return Err(CommandError::Conflict("battle plan sharing is already in the requested state"));
            }
        }
        Command::Operations(crate::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(owner), enabled }) => {
            crate::sim::intelligence_coordination::can_set_allied_plans_visible(w, CountryId(*owner), *enabled)?;
            if w.intel.coordination.countries.get(*owner as usize).is_some_and(|r| r.show_allied_plans == *enabled) {
                return Err(CommandError::Conflict("allied plan visibility is already in the requested state"));
            }
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(owner), slot }) => {
            crate::sim::cmd_intelligence::can_recruit_operative(w, CountryId(*owner), *slot)?
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::RecruitCandidate { owner: CountryId(owner), candidate }) => {
            crate::sim::cmd_intelligence::can_recruit_candidate(w, CountryId(*owner), *candidate)?
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::RetireOperative { owner: CountryId(owner), slot }) => {
            crate::sim::cmd_intelligence::can_retire_operative(w, CountryId(*owner), *slot)?
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::OperativeEventChoice { owner: CountryId(owner), dispatch_id, option }) => {
            let event = crate::sim::operative_events::sim_player_operative_event(w, CountryId(*owner))
                .ok_or(CommandError::Conflict("no operative event is waiting"))?;
            if event.dispatch_id != *dispatch_id || !event.choices.iter().any(|o| o.index == *option) {
                return Err(CommandError::Stale("operative event option is stale, hidden or unavailable"));
            }
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::PrepareCoordinatedStrike {
            owner: CountryId(owner),
            operation,
            target,
            operatives,
            strategic_region,
            wing,
            mission,
        }) => crate::sim::intel_operation_effects::can_prepare_coordinated_strike(
            w,
            CountryId(*owner),
            *operation,
            *target,
            operatives,
            *strategic_region,
            *wing,
            *mission,
        )?,
        Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(owner),
            operation,
            target,
            operatives,
        }) => crate::sim::cmd_intelligence::can_prepare_operation(w, CountryId(*owner), *operation, *target, operatives)?,
        Command::Intelligence(crate::sim::IntelligenceCommand::CancelOperation { owner: CountryId(owner), operation, target }) => {
            crate::sim::cmd_intelligence::can_cancel_operation(w, CountryId(*owner), *operation, *target)?
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyCreation { owner: CountryId(owner) }) => {
            if !w.people.agency.get(*owner as usize).and_then(Option::as_ref).is_some_and(|a| !a.created) {
                return Err(CommandError::Conflict("agency is not being created"));
            }
        }
        Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyUpgrade { owner: CountryId(owner) }) => {
            if !w.people.agency.get(*owner as usize).and_then(Option::as_ref).is_some_and(|a| a.created && a.building.is_some()) {
                return Err(CommandError::Conflict("agency upgrade is not being built"));
            }
        }
        _ => return Err(CommandError::WrongDomain("intelligence")),
    }
    apply_checked_and_reconcile(w, command)?;
    Ok(())
}

/// Player statecraft commands (diplomacy, market, exiles, invasions, paradrops, laws,
/// decisions, missions, doctrines, manufacturers, occupation). They run on a staged copy
/// through `apply_statecraft_reporting` and commit only on success, so a refusal never
/// leaves a partial change; otherwise the same contract as `try_apply_administration_command`.
pub(crate) fn try_apply_statecraft_command(w: &mut World, command: &Command) -> Result<(), CommandError> {
    let mut staged = w.clone();
    let recruitment_before = recruitment_source_signature(&staged);
    apply_statecraft_reporting(&mut staged, command)?;
    reconcile_after_commands(&mut staged);
    if recruitment_source_signature(&staged) != recruitment_before
        && let Err(reason) = crate::sim::state_recruitment::reconcile_state_recruitment(&mut staged)
    {
        note_reward_failure(&mut staged, CountryId(NONE), &reason);
    }
    *w = staged;
    Ok(())
}

/// The statecraft handlers. Each refuses with a reason, including a request that would
/// change nothing, where it used to return silently; `apply` ignores the result.
pub(crate) fn apply_statecraft_reporting(w: &mut World, cmd: &Command) -> Result<(), CommandError> {
    match cmd {
        Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { owner: CountryId(owner), target }) => {
            crate::sim::non_aggression::can_break_non_aggression(w, *owner, *target)?;
            break_non_aggression(w, CountryId(*owner), *target);
        }
        Command::Diplomacy(crate::sim::DiplomacyCommand::ImproveRelations { owner: CountryId(owner), target, on }) => {
            if *on {
                start_improving_relations(w, *owner, *target)?;
            } else if !stop_improving_relations(w, *owner, *target) {
                return Err(CommandError::Conflict("not improving relations with that country"));
            }
        }
        Command::Diplomacy(crate::sim::DiplomacyCommand::Embargo { owner: CountryId(owner), target, on }) => {
            let cost = crate::sim::market::embargo_cost_hundredths(w, CountryId(*owner));
            crate::sim::market::can_change_embargo(w, *owner, *target, *on)?;
            if !set_embargo(w, *owner, *target, *on) {
                return Err(CommandError::Conflict("embargo already in that state"));
            }
            if *on && let Some(pp) = w.politics.political_power.get_mut(*owner as usize) {
                *pp -= cost;
            }
        }
        Command::Diplomacy(crate::sim::DiplomacyCommand::RecallAttache { owner: CountryId(owner), target }) => {
            if !recall_attache(w, CountryId(*owner), CountryId(*target)) {
                return Err(CommandError::Conflict("no attaché of ours in that country"));
            }
        }
        Command::Diplomacy(crate::sim::DiplomacyCommand::ReleaseCountry { owner: CountryId(owner), target, puppet }) => {
            if !release_country(w, CountryId(*owner), *target, *puppet) {
                return Err(CommandError::Forbidden("no cores of that country to release"));
            }
        }
        Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy {
            owner: CountryId(owner),
            subject: CountryId(subject),
            increase,
        }) => {
            let (tier, cost) =
                crate::sim::world_autonomy::check_subject_autonomy_change(w, CountryId(*owner), CountryId(*subject), *increase)?;
            let freedom = w.diplomacy.subjects.autonomy_freedom.get(*subject as usize).copied().unwrap_or(0) as f64 / 10_000.0;
            if !set_subject_autonomy(w, CountryId(*subject), CountryId(*owner), &tier, freedom) {
                return Err(CommandError::Conflict("autonomy unchanged"));
            }
            if let Some(pp) = w.politics.political_power.get_mut(*owner as usize) {
                *pp -= cost;
            }
            if let Some(day) = w.diplomacy.subjects.autonomy_level_changed_day.get_mut(*subject as usize) {
                *day = w.day;
            }
        }
        Command::Diplomacy(crate::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(owner), exile: CountryId(exile) }) => {
            crate::sim::exile::check_reinstate_exile(w, *owner, *exile)?;
            if !crate::sim::exile::end_exile(w, *exile) {
                return Err(CommandError::Conflict("exile not reinstated"));
            }
        }
        Command::Diplomacy(crate::sim::DiplomacyCommand::EquipExile { owner: CountryId(owner), exile: CountryId(exile) }) => {
            crate::sim::exile::check_equip_exile(w, *owner, *exile)?;
            let gap = exile_equipment_gap(w, *exile);
            if send_to_exile(w, *owner, *exile, gap, [0; KINDS]).iter().all(|&sent| sent == 0) {
                return Err(CommandError::Conflict("nothing sent to the exile"));
            }
        }
        Command::Economy(crate::sim::EconomyCommand::SetMarketOffer { owner: CountryId(owner), kind, amount, price }) => {
            if !crate::sim::market::market_open(w, *owner) {
                return Err(CommandError::Forbidden("this country cannot use the equipment market"));
            }
            if !set_market_offer(w, CountryId(*owner), *kind, *amount, *price) {
                return Err(CommandError::Conflict("market offer unchanged"));
            }
        }
        Command::Economy(crate::sim::EconomyCommand::SetMarketModelOffer {
            owner: CountryId(owner),
            kind,
            model,
            amount,
            price,
            captured,
        }) => {
            if !crate::sim::market::market_open(w, *owner) {
                return Err(CommandError::Forbidden("this country cannot use the equipment market"));
            }
            set_market_pool_offer(w, CountryId(*owner), *kind, *model, *amount, *price, *captured)?;
        }
        Command::Economy(crate::sim::EconomyCommand::BuyFromMarket {
            owner: CountryId(owner),
            seller: CountryId(seller),
            kind,
            amount,
            factories,
        }) => {
            buy_from_market(w, CountryId(*owner), CountryId(*seller), *kind, *amount, *factories)?;
        }
        Command::Economy(crate::sim::EconomyCommand::BuyModelFromMarket {
            owner: CountryId(owner),
            seller: CountryId(seller),
            kind,
            model,
            amount,
            factories,
            captured,
        }) => {
            buy_pool_from_market(w, CountryId(*owner), CountryId(*seller), *kind, *model, *amount, *factories, *captured)?;
        }
        Command::Economy(crate::sim::EconomyCommand::CancelPurchase { owner: CountryId(owner), contract }) => {
            if !w.commerce.equipment_market.purchase_contracts.iter().any(|p| p.id == *contract && p.buyer == *owner) {
                return Err(CommandError::NotFound("purchase contract"));
            }
            if !cancel_purchase(w, *contract) {
                return Err(CommandError::Conflict("contract unchanged"));
            }
        }
        Command::NavalInvasion(crate::sim::NavalInvasionCommand::CreateNavalInvasion { owner: CountryId(owner), target, divisions }) => {
            create_naval_invasion(w, CountryId(*owner), *target, divisions)?;
        }
        Command::NavalInvasion(crate::sim::NavalInvasionCommand::ExecuteNavalInvasion { owner: CountryId(owner), plan }) => {
            execute_naval_invasion(w, CountryId(*owner), *plan)?;
        }
        Command::NavalInvasion(crate::sim::NavalInvasionCommand::CancelNavalInvasion { owner: CountryId(owner), plan }) => {
            let before = w.naval.invasions.len();
            w.naval.invasions.retain(|p| !(p.id == *plan && p.owner == *owner));
            if w.naval.invasions.len() == before {
                return Err(CommandError::NotFound("naval invasion plan"));
            }
        }
        Command::Paradrop(crate::sim::ParadropCommand::CreateAirInvasion { owner: CountryId(owner), target, divisions }) => {
            crate::sim::paradrop::create_air_invasion(w, CountryId(*owner), *target, divisions)?;
        }
        Command::Paradrop(crate::sim::ParadropCommand::ExecuteAirInvasion { owner: CountryId(owner), plan }) => {
            crate::sim::paradrop::execute_air_invasion(w, CountryId(*owner), *plan)?;
        }
        Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion { owner: CountryId(owner), plan }) => {
            let flights = w
                .air
                .airborne_runtime
                .flights
                .iter()
                .filter(|f| f.owner == *owner && f.plan == Some(*plan))
                .map(|f| f.id)
                .collect::<Vec<_>>();
            for &flight in &flights {
                if let Err(e) = cancel_airborne_flight(w, flight, crate::sim::nuclear_strikes::military_hour(w)) {
                    diag!("airborne cancellation refused: {e}");
                    return Err(CommandError::forbidden(format!("airborne cancellation refused: {e}")));
                }
            }
            let before = w.air.invasions.len();
            w.air.invasions.retain(|p| !(p.id == *plan && p.owner == *owner));
            if flights.is_empty() && w.air.invasions.len() == before {
                return Err(CommandError::NotFound("airborne invasion plan"));
            }
        }
        Command::Paradrop(crate::sim::ParadropCommand::SetAirInvasionTransports { owner: CountryId(owner), plan, wings }) => {
            designate_airborne_transports(w, CountryId(*owner), *plan, wings)?;
        }
        Command::Paradrop(crate::sim::ParadropCommand::Paradrop { owner: CountryId(owner), division, target }) => {
            let plan = crate::sim::paradrop::paradrop_plan(w, CountryId(*owner), *division, *target)?;
            if !drop_division(w, CountryId(*owner), *division, *target, &plan) {
                return Err(CommandError::Forbidden("paradrop refused (division, transports or range)"));
            }
        }
        Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(owner), state }) => {
            let s = *state as usize;
            if !((*owner as usize) < w.st.n_countries
                && w.state_owner.get(s).copied() == Some(CountryId(*owner))
                && crate::sim::world_map_state::state_holder(w, s) == *owner
                && !w.state_grid.state_scorched.get(s).copied().unwrap_or(true))
            {
                return Err(CommandError::Forbidden("scorched earth refused"));
            }
            if let Some(scorched) = w.state_grid.state_scorched.get_mut(s) {
                *scorched = true;
            }
        }
        Command::Operations(crate::sim::OperationsCommand::SetMilitarySpirit { owner: CountryId(owner), idea }) => {
            set_military_spirit(w, CountryId(*owner), idea)?
        }
        Command::Country(crate::sim::CountryCommand::SetLaw { owner: CountryId(owner), idea }) => {
            let st = w.st.clone();
            let c = *owner as usize;
            let Some((_, _, ok)) = crate::sim::world_country::law_options(w, CountryId(*owner))
                .into_iter()
                .flat_map(|(_, opts)| opts)
                .find(|(i, _, _)| i == idea)
            else {
                return Err(CommandError::Invalid("unknown law"));
            };
            if !ok || w.politics.ideas.get(c).is_some_and(|ideas| ideas.contains(idea)) {
                return Err(CommandError::Forbidden("law refused (unavailable or unaffordable)"));
            }
            let Some(def) = st.idea_data.ideas.get(idea) else {
                return Err(CommandError::Invalid("unknown law"));
            };
            if let Some(law) = ConscriptionLaw::from_id(idea)
                && !set_conscription_law(w, CountryId(*owner), law)
            {
                return Err(CommandError::Forbidden("conscription law refused"));
            }
            if let Some(pp) = w.politics.political_power.get_mut(c) {
                *pp -= def.cost * 100;
            }
            let replaced: Vec<String> = w
                .politics
                .ideas
                .get(c)
                .into_iter()
                .flatten()
                .filter(|i| st.idea_data.ideas.get(i.as_str()).is_some_and(|d| d.law && d.category == def.category))
                .cloned()
                .collect();
            for old in replaced {
                crate::sim::idea_lifecycle::revoke_idea(w, *owner, &old);
            }
            crate::sim::idea_lifecycle::grant_idea(w, *owner, idea);
        }
        Command::Country(crate::sim::CountryCommand::TakeDecision { owner: CountryId(owner), decision }) => {
            if crate::sim::world_decisions::decision_state(w, CountryId(*owner), *decision).map(|s| s.0) != Some(decision_state::READY)
                || crate::sim::decision_lifecycle::decision_numbers(w, CountryId(*owner), *decision).is_none()
            {
                return Err(CommandError::Forbidden("decision unavailable"));
            }
            take_decision(w, CountryId(*owner), *decision);
        }
        Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(owner), mission }) => {
            complete_selectable_mission(w, CountryId(*owner), *mission)?;
        }
        Command::Country(crate::sim::CountryCommand::TakeTargetedDecision { .. }) => {
            match crate::sim::targeted_decision_frontend::apply_targeted_command(w, cmd) {
                Some((_, TargetedFeedback::Started(_) | TargetedFeedback::Completed | TargetedFeedback::PartiallyApplied)) => {}
                _ => return Err(CommandError::Forbidden("targeted decision unavailable")),
            }
        }
        Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(owner), doctrine }) => {
            let folder = w.st.doctrine_data.nodes.get(doctrine).map(|n| n.folder.as_str()).unwrap_or("");
            let held = w.research.doctrines.grand_doctrines.get(*owner as usize);
            if folder.is_empty() || held.is_none_or(|list| list.iter().any(|h| h == doctrine)) {
                return Err(CommandError::Forbidden("grand doctrine refused"));
            }
            set_grand_doctrine(w, CountryId(*owner), doctrine);
        }
        Command::Country(crate::sim::CountryCommand::SetSubDoctrine { owner: CountryId(owner), track, doctrine }) => {
            set_sub_doctrine(w, CountryId(*owner), track, doctrine, true)?
        }
        Command::Economy(crate::sim::EconomyCommand::AssignMio { owner: CountryId(owner), line_id, organization }) => {
            let m = match organization {
                Some(token) => Some(
                    crate::sim::mio::mio_of(w, aoww_types::CountryId(*owner), token)
                        .ok_or(CommandError::Invalid("unknown manufacturer"))?,
                ),
                None => None,
            };
            if !assign_mio(w, CountryId(*owner), *line_id, m) {
                return Err(CommandError::Conflict("manufacturer unchanged"));
            }
        }
        Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(owner), target, law }) => {
            crate::sim::occupation_rules::occupation_law_check(w, CountryId(*owner), *target, *law)?;
            if let Some(t) = target {
                if *t == *owner || (*t as usize) >= w.st.n_countries {
                    return Err(CommandError::Invalid("invalid occupation target"));
                }
                if let Some(p) = w.occupation.occupation_policies.iter_mut().find(|p| p.0 == *owner && p.1 == *t) {
                    if p.2 == *law as u32 {
                        return Err(CommandError::Conflict("occupation law unchanged"));
                    }
                    p.2 = *law as u32;
                } else {
                    w.occupation.occupation_policies.push((*owner, *t, *law as u32));
                    w.occupation.occupation_policies.sort_unstable_by_key(|p| (p.0, p.1));
                }
            } else {
                let Some(slot) = w.occupation.default_occupation_law.get_mut(*owner as usize) else {
                    return Err(CommandError::InvalidOwner(CountryId(*owner)));
                };
                if *slot == *law {
                    return Err(CommandError::Conflict("occupation law unchanged"));
                }
                *slot = *law;
            }
        }
        _ => return Err(CommandError::WrongDomain("statecraft")),
    }
    Ok(())
}

pub(crate) fn reconcile_after_commands(w: &mut World) {
    crate::sim::world_country::reconcile_catalog_control(w);
    crate::sim::sea_supply::retire_inactive_shipments(w);
    prune_ai_naval_staging(w);
    prune_ai_airborne(w);
    crate::sim::peace::war_coalitions::prune_war_coalitions(w);
    prune_naval_strength_observations(w);
    reconcile_missile_launchers(w);
    reconcile_army_abilities(w);
    plan_orders(w);
    reconcile_faction_theaters(w);
    reconcile_intelligence_coordination(w);
    crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w);
    reconcile_bombing_damage(w);
}
