//! Player-owned operative lifecycle, operation commands and visibility-safe projections.
use super::{Action, Query};
use crate::assets::loc::Loc;
use crate::sim::CountryId;
use crate::sim::{Command, World};
use crate::view::government::{OperativeModifierView, OperativeStatus};
use serde_json::{Value, json};

fn target(w: &World, tag: &str) -> Result<u16, String> {
    w.st.tags
        .iter()
        .position(|t| t.eq_ignore_ascii_case(tag))
        .and_then(|i| u16::try_from(i).ok())
        .ok_or_else(|| "unknown intelligence target tag".into())
}
fn operation(w: &World, id: &str) -> Result<usize, String> {
    w.st.intel_data
        .operation_index
        .get(id)
        .copied()
        .filter(|&i| w.st.intel_data.operations.get(i).is_some_and(|d| d.id == id))
        .or_else(|| w.st.intel_data.operations.iter().position(|d| d.id == id))
        .ok_or_else(|| "unknown operation id".into())
}
pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    let command = match action {
        Action::SpymasterSet { country } => {
            let country = target(w, country)?;
            aoww_core::sim::intelligence_coordination::can_set_spymaster(w, CountryId(owner), CountryId(country))?;
            Command::Operations(crate::sim::OperationsCommand::SetSpymaster { owner: CountryId(owner), country })
        }
        Action::AgencyEmblemSet { picture } => {
            aoww_core::sim::intelligence_coordination::can_set_agency_emblem(w, CountryId(owner), picture)?;
            Command::Operations(crate::sim::OperationsCommand::SetAgencyEmblem { owner: CountryId(owner), picture: picture.clone() })
        }
        Action::PlanSharingSet { enabled } => {
            aoww_core::sim::intelligence_coordination::can_set_plan_sharing(w, CountryId(owner), *enabled)?;
            Command::Operations(crate::sim::OperationsCommand::SetPlanSharing { owner: CountryId(owner), enabled: *enabled })
        }
        Action::AlliedPlansVisible { enabled } => {
            aoww_core::sim::intelligence_coordination::can_set_allied_plans_visible(w, CountryId(owner), *enabled)?;
            Command::Operations(crate::sim::OperationsCommand::SetAlliedPlansVisible { owner: CountryId(owner), enabled: *enabled })
        }
        Action::OperativeRecruit { slot } => {
            aoww_core::sim::cmd_intelligence::can_recruit_operative(w, CountryId(owner), *slot)?;
            Command::Intelligence(crate::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(owner), slot: *slot })
        }
        Action::OperativeEventChoice { dispatch_id, option } => {
            let event = crate::query::operative_events::player_operative_event(&crate::query::RULES, w, owner)
                .ok_or("no operative event is waiting")?;
            if event.dispatch_id != *dispatch_id || !event.choices.iter().any(|o| o.index == *option) {
                return Err("operative event option is stale, hidden or unavailable".into());
            }
            Command::Intelligence(crate::sim::IntelligenceCommand::OperativeEventChoice {
                owner: CountryId(owner),
                dispatch_id: *dispatch_id,
                option: *option,
            })
        }
        Action::OperativeHire { candidate } => {
            aoww_core::sim::cmd_intelligence::can_recruit_candidate(w, CountryId(owner), *candidate)?;
            Command::Intelligence(crate::sim::IntelligenceCommand::RecruitCandidate { owner: CountryId(owner), candidate: *candidate })
        }
        Action::OperativeRetire { slot } => {
            aoww_core::sim::cmd_intelligence::can_retire_operative(w, CountryId(owner), *slot)?;
            Command::Intelligence(crate::sim::IntelligenceCommand::RetireOperative { owner: CountryId(owner), slot: *slot })
        }
        Action::IntelCoordinatedStrikePrepare { operation: id, target: tag, operatives, strategic_region, wing, mission } => {
            let operation = operation(w, id)?;
            let target = target(w, tag)?;
            let mission = match mission.as_str() {
                "port_strike" => crate::sim::AirMission::PortStrike,
                "naval_strike" => crate::sim::AirMission::NavalStrike,
                _ => return Err("select port_strike or naval_strike".into()),
            };
            aoww_core::sim::intel_operation_effects::can_prepare_coordinated_strike(
                w,
                CountryId(owner),
                operation,
                target,
                operatives,
                *strategic_region,
                *wing,
                mission,
            )?;
            Command::Intelligence(crate::sim::IntelligenceCommand::PrepareCoordinatedStrike {
                owner: CountryId(owner),
                operation,
                target,
                operatives: operatives.clone(),
                strategic_region: *strategic_region,
                wing: *wing,
                mission,
            })
        }
        Action::IntelOperationPrepare { operation: id, target: tag, operatives } => {
            let operation = operation(w, id)?;
            let target = target(w, tag)?;
            aoww_core::sim::cmd_intelligence::can_prepare_operation(w, CountryId(owner), operation, target, operatives)?;
            Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(owner),
                operation,
                target,
                operatives: operatives.clone(),
            })
        }
        Action::IntelOperationCancel { operation: id, target: tag } => {
            let operation = operation(w, id)?;
            let target = target(w, tag)?;
            aoww_core::sim::cmd_intelligence::can_cancel_operation(w, CountryId(owner), operation, target)?;
            Command::Intelligence(crate::sim::IntelligenceCommand::CancelOperation { owner: CountryId(owner), operation, target })
        }
        Action::AgencyCancelCreation => {
            if !w.people.agency.get(owner as usize).and_then(Option::as_ref).is_some_and(|a| !a.created) {
                return Err("agency is not being created".into());
            }
            Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyCreation { owner: CountryId(owner) })
        }
        Action::AgencyCancelUpgrade => {
            if !w.people.agency.get(owner as usize).and_then(Option::as_ref).is_some_and(|a| a.created && a.building.is_some()) {
                return Err("agency upgrade is not being built".into());
            }
            Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyUpgrade { owner: CountryId(owner) })
        }
        _ => return Err("unsupported intelligence action".into()),
    };
    // Refusals, including requests already in the requested state, come from
    // `World::try_apply_intelligence_command` when the runtime applies it.
    Ok(command)
}
fn effects(rows: &[OperativeModifierView], loc: Option<&Loc>) -> Vec<Value> {
    rows.iter()
        .map(|e| {
            json!({"trait":e.trait_id,"modifier":e.key,"value":e.value,"supported":e.supported,
        "name":loc.map(|l|l.resolve(&e.key)).unwrap_or_else(||e.key.clone())})
        })
        .collect()
}
fn count(value: &crate::intel_visibility::IntelCount) -> Value {
    match value {
        crate::intel_visibility::IntelCount::Unknown => json!({"kind":"unknown"}),
        crate::intel_visibility::IntelCount::Range { lower, upper } => json!({"kind":"range","lower":lower,"upper":upper}),
        crate::intel_visibility::IntelCount::Exact(n) => json!({"kind":"exact","value":n}),
    }
}
fn type_counts(rows: &[crate::view::government::IntelTypeCount]) -> Vec<Value> {
    rows.iter().map(|row| json!({"type":row.key,"name":row.name,"count":count(&row.count)})).collect()
}

#[cfg(test)]
#[path = "intelligence_operative_event_tests.rs"]
mod operative_event_tests;
pub(super) fn query(w: &World, owner: u16, q: &Query, loc: Option<&Loc>) -> Result<Vec<Value>, String> {
    let snap = crate::query::take_snapshot(&crate::query::RULES, w);
    let panel = crate::query::government::intelligence_panel(&crate::query::RULES, w, &snap, owner, None);
    let rows=match q.topic.as_str() {
        "intel_operation_effects"=>vec![json!({"direct_rewards":aoww_core::sim::intel_operation_effects::direct_intel_rewards(w, CountryId(owner)),"coordinated_strikes":aoww_core::sim::intel_operation_effects::coordinated_strike_results(w, CountryId(owner)),"choices":aoww_core::sim::intel_operation_effects::coordinated_strike_choices(w, CountryId(owner))})],
        "intelligence_coordination"=>{let c=&panel.coordination;vec![json!({"spymaster":c.spymaster,"spymaster_tag":c.spymaster_name,"cooldown_days":c.cooldown_days,"bonus_slots":c.bonus_slots,"pp_cost_raw":c.pp_cost,"initiative_cost":c.initiative_cost,"share_plans":c.share_plans,"show_allied_plans":c.show_allied_plans,"shared_plan_count":c.shared_plan_count,"emblem":panel.agency_picture,"candidates":c.candidates.iter().map(|r|json!({"country":r.country,"tag":r.name,"upgrades":r.upgrades,"available":r.available,"reason":r.reason})).collect::<Vec<_>>()})]},
        "agency_emblems"=>panel.coordination.emblems.iter().map(|e|json!({"picture":e,"selected":panel.agency_picture.as_ref()==Some(e),"available":aoww_core::sim::intelligence_coordination::can_set_agency_emblem(w, CountryId(owner),e).is_ok(),"reason":aoww_core::sim::intelligence_coordination::can_set_agency_emblem(w, CountryId(owner),e).err().map(|error| error.to_string())})).collect(),
        "allied_battle_plans"=>crate::query::app::visible_battle_plan_lines(w,owner).into_iter().filter(|(c,_)|*c!=owner).map(|(c,p)|json!({"owner":c,"tag":w.st.tags.get(usize::from(c)),"id":p.id,"kind":format!("{:?}",p.kind),"active":p.active,"path":p.path,"read_only":true})).collect(),
        "operative_events"=>crate::query::operative_events::player_operative_event(&crate::query::RULES, w,owner).into_iter().map(|e|
            json!({"dispatch_id":e.dispatch_id,"actor_id":e.actor_id,"event_id":e.event_id,"title":e.title,"desc":e.desc,
                "actor_name":e.actor_name,"recipient":e.recipient,"originator":e.originator,"root":e.root,"from":e.from,
                "from_from_country":e.from_from_country,"from_from_state":e.from_from_state,
                "choices":e.choices.iter().map(|o|json!({"option":o.index,"name":o.name})).collect::<Vec<_>>()})).collect(),
        "operative_candidates"=>panel.candidates.iter().map(|k|json!({"candidate":k.id,"name":k.name,"traits":k.traits,
            "nationalities":k.nationalities,"recruitment_days":k.recruitment_days,"available":k.can_hire,
            "reason":aoww_core::sim::cmd_intelligence::can_recruit_candidate(w, CountryId(owner),k.id).err().map(|error| error.to_string()),"effects":effects(&k.effects,loc),"diagnostics":k.diagnostics})).collect(),
        "operatives"=>panel.operatives.iter().map(|o| {
            let (status,captor,days,operation)=match &o.status {
                OperativeStatus::Empty=>("empty",None,None,None),
                OperativeStatus::Recruiting{days_left,..}=>("recruiting",None,Some(*days_left),None),
                OperativeStatus::Training(n)=>("training",None,Some(*n),None),
                OperativeStatus::Captured{captor,days_left}=>("captured",captor.as_ref().map(|c|c.original_tag.clone()),Some(*days_left),None),
                OperativeStatus::Network=>("network",None,None,None),
                OperativeStatus::Operation(id)=>("operation",None,None,Some(id.clone())),
                OperativeStatus::Mission{..}=>("mission",None,None,None),
                OperativeStatus::Ready=>("ready",None,None,None),
            };
            json!({"slot":o.slot,"name":o.name,"status":status,"captor":captor,"days_left":days,"operation":operation,
                "mission":match &o.status {OperativeStatus::Mission{key,target,anchor}=>Some(json!({"kind":key,"target_id":target,"anchor":anchor})),_=>None},
                "traits":o.traits,"nationalities":o.nationalities,"xp":o.xp_milli as f64/1000.0,"skill_level":o.skill_level,"trait_progress":o.trait_progress,
                "refresh_days":o.refresh_days,"can_recruit":o.can_recruit,"can_retire":o.can_retire,"available":o.can_recruit||o.can_retire,
                "effects":effects(&o.effects,loc),"diagnostics":o.diagnostics})
        }).collect(),
        "intel_operations"=>w.st.tags.iter().enumerate().filter(|&(t,_)|t!=owner as usize&&w.alive.get(t).copied().unwrap_or(false)
            &&q.target.is_none_or(|selected|selected==aoww_types::cast::to_u32(t))).flat_map(|(t,tag)| {
            crate::query::government::intelligence_panel(&crate::query::RULES, w,&snap,owner,Some(aoww_types::cast::to_u16(t))).operations.into_iter().map(move|op|json!({
                "operation":op.key,"target":tag,"target_id":t,"name":loc.map(|l|l.resolve(&op.key)).unwrap_or_else(||op.key.clone()),
                "network_required":op.network_required,"visibility_rule":op.visibility_rule,"operatives_required":op.operatives_required,"operative_slots":op.operative_slots,
                "risk_chance":op.risk_chance,"extra_chance":op.extra_chance,"days":op.days,"days_left":op.days_left,
                "available":op.can_prepare,"can_cancel":op.can_cancel,"reason":op.reason,
                "preparation_error":op.preparation_error,"preparation":op.preparation.as_ref().map(|p|json!({"cost_factor":p.factor,"phases":p.phases,"started":p.started,"legacy_paid":p.legacy_paid,"allocated_factories":p.allocated_factories,"refund_all_on_cancel":p.refund_all_on_cancel,"coup_ideology":p.coup_ideology,"coup_state":p.coup_state,"equipment":p.equipment.iter().map(|(id,required,collected,available,refundable)|json!({"equipment":id,"required":required,"collected":collected,"available":available,"return_on_complete":refundable})).collect::<Vec<_>>(),"factory_work":p.factory_work.iter().map(|(amount,total,remaining)|json!({"factories":amount,"total_factory_days":total,"remaining_factory_days":remaining})).collect::<Vec<_>>()}))}))
        }).collect(),
        "intel_visibility"=>w.st.tags.iter().enumerate().filter(|&(t,_)|t!=owner as usize&&w.alive.get(t).copied().unwrap_or(false)
            &&q.target.is_none_or(|selected|selected==aoww_types::cast::to_u32(t))).filter_map(|(t,tag)| {
            let row=crate::query::government::country_intel_row(&crate::query::RULES, w,owner,aoww_types::cast::to_u16(t))?;let i=&row.intel;let c=&row.capabilities;
            let totals=&row.counts;
            let research=crate::query::client::foreign_research_intel(&crate::query::RULES, w,owner,aoww_types::cast::to_u16(t)).map(|r|json!({
                "categories":["civilian","army","navy","air"],"completed_counts":r.completed_counts,
                "completed":r.completed,"current":r.current}));
            let capabilities=json!({"focus_tree":c.focus_tree,"current_focus":c.current_focus,"focus_progress":c.focus_progress,
                "tech_counts":c.tech_counts,"previous_research":c.previous_research,"current_research":c.current_research,
                "grand_doctrines":c.grand_doctrines,"subdoctrines":c.subdoctrines,"mastery":c.mastery,"ideas":c.ideas,
                "basic_templates":c.basic_templates,"exact_templates":c.exact_templates,"equipment_ratio":c.equipment_ratio,
                "army_designs":c.army_designs,"navy_classes":c.navy_classes,"navy_designs":c.navy_designs,"air_classes":c.air_classes,"air_designs":c.air_designs,
                "trade_partners":c.trade_partners,"trade_routes":c.trade_routes,"resource_routes":c.resource_routes,"resource_tooltips":c.resource_tooltips,
                "trade_amounts":c.trade_amounts,"anti_air_reduction":c.anti_air_reduction,"navy_categories":c.navy_categories,"raid_launch_warning":c.raid_launch_warning,
                "supply_routes":c.supply_routes,"supply_tooltips":c.supply_tooltips,"railway_status":c.railway_status,"naval_ports":c.naval_ports,"air_ports":c.air_ports,
                "naval_port_detail":c.naval_port_detail,"air_port_detail":c.air_port_detail,"map_bonus":c.map_bonus});
            let supply=crate::query::client::foreign_supply_intel(&crate::query::RULES, w,owner,aoww_types::cast::to_u16(t)).map(|r|json!({
                "railways":r.railways.into_iter().map(|(from,to,level,damage)|json!({"from":from,"to":to,"working_level":level,"damage":damage})).collect::<Vec<_>>(),
                "hubs":r.hubs.into_iter().map(|(province,level,capacity)|json!({"province":province,"working_level":level,"capacity":capacity})).collect::<Vec<_>>() }));
            Some(json!({"target":tag,"target_id":t,"levels":i.levels,"available":true,
                "sources":{"direct":i.direct,"diplomatic":i.diplomatic,"shared":i.alliance,"cipher":i.cipher,"legacy_crypto":i.legacy_crypto,
                    "air_recon":i.air_recon,"radar":i.radar,"combat":i.combat,"captured_operative":i.captured_operative,"network":i.network,"operation_tokens":i.operation_tokens,"operation_rewards":i.operation_rewards},
                "network_coverage_known":i.network_coverage_known,"operation_token_targets_known":i.operation_token_targets_known,
                "factories":row.factories.iter().map(count).collect::<Vec<_>>(),"fuel":count(&row.fuel),"manpower":count(&row.manpower),
                "convoys":count(&row.convoys),"divisions":count(&row.divisions),"ships":count(&row.ships),"airwings":count(&row.airwings),
                "trucks":count(&totals.trucks),"trains":count(&totals.trains),"supply_fulfillment":count(&totals.supply),
                "army_manpower":count(&totals.army_manpower),"template_units":totals.template_units.as_deref().map(type_counts),
                "army_stockpile":type_counts(&totals.army_stockpile),"fleets":count(&totals.fleets),"taskforces":count(&totals.taskforces),
                "ship_types":totals.ship_types.as_deref().map(type_counts),"navy_manpower":count(&totals.navy_manpower),
                "airwing_types":type_counts(&totals.airwing_types),"air_manpower":count(&totals.air_manpower),
                "trade_amounts":row.trade_amounts.as_ref().map(|r|json!({"resources":crate::sim::res::NAMES,"imported":r.imported,"exported":r.exported})),
                "anti_air_reduction":row.anti_air_reduction.as_ref().map(|states|states.iter().map(|(state,reduction)|json!({"state":state,"reduction":reduction})).collect::<Vec<_>>()),
                "navy_categories":row.navy_categories,"raid_in_flight_warning":row.raid_in_flight_warning,
                "capabilities":capabilities,"research":research,"supply":supply}))
        }).collect(),
        _=>return Err("unknown intelligence query topic".into()),
    };
    Ok(rows)
}

#[cfg(test)]
#[path = "intelligence_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "intelligence_operation_effect_action_tests.rs"]
mod operation_effect_action_tests;

#[cfg(test)]
#[path = "intelligence_coordination_contract_tests.rs"]
mod coordination_contract_tests;
