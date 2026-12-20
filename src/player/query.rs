use super::*;

pub(super) fn country(w: &World, owner: u16) -> Result<usize, String> {
    let c = owner as usize;
    if c >= w.st.n_countries {
        return Err("player country is invalid".into());
    }
    Ok(c)
}

fn event(w: &World, owner: u16, loc: Option<&Loc>) -> Option<Value> {
    let &(index, from) = w.event_queue.player_events.get(owner as usize)?.front()?;
    let def = w.st.events.events.get(index as usize)?;
    let mut view = w.clone(); // event_choices temporarily changes script FROM; the query is read-only.
    let label = |s: &str| loc.map_or_else(|| s.to_owned(), |l| l.resolve(s));
    let options: Vec<_> = crate::script::event_sources::player_event_choices(&mut view, index, crate::sim::CountryId(owner), from)
        .into_iter()
        .filter_map(|i| def.options.get(i as usize).map(|o| json!({"option":i,"name":label(&o.name)})))
        .collect();
    Some(json!({"id":def.id,"title":label(&def.title),"description":label(&def.desc),"options":options}))
}

fn reward_warnings(w: &World, owner: u16, loc: Option<&Loc>) -> Vec<Value> {
    let chinese = loc.is_some_and(|l| l.language.contains("chinese"));
    crate::query::client::script_reward_warnings(w, owner)
        .into_iter()
        .map(|keyword| {
            let message =
                if chinese { format!("獎勵未完全執行：{keyword}") } else { format!("Reward not fully applied: {keyword}") };
            json!({"kind":"script_reward_incomplete","keyword":keyword,"message":message})
        })
        .collect()
}

pub fn observe(w: &World, owner: u16, revision: u64, loc: Option<&Loc>) -> Result<Value, String> {
    let c = country(w, owner)?;
    let label = |s: &str| loc.map_or_else(|| s.to_owned(), |l| l.resolve(s));
    let slots = w.research.research_slots.get(c).copied().unwrap_or(0) as usize;
    let current_research = w.research.current_research.get(c).map_or(&[][..], Vec::as_slice);
    let research: Vec<_> = (0..slots)
        .map(|slot| match current_research.get(slot).copied().flatten() {
            Some((tech, progress, total)) => {
                let id = w.st.tech.techs.get(tech as usize).map_or("", |t| t.id.as_str());
                json!({"slot":slot,"technology":id,"name":label(id),"days_left":total.saturating_sub(progress)})
            }
            None => json!({"slot":slot,"technology":null}),
        })
        .collect();
    let focus = w.focus.tree.get(c).copied().flatten().and_then(|ti| {
        w.focus.current.get(c).copied().flatten().and_then(|(i, progress)| {
            let f = w.st.focus.trees.get(ti)?.focuses.get(i as usize)?;
            Some(json!({"id":f.id,"name":label(&f.id),"days_left":f.days.saturating_sub(progress)}))
        })
    });
    let lines = w.production.production_lines.get(c).map_or(&[][..], Vec::as_slice);
    let assigned: u64 = lines.iter().map(|l| l.factories as u64).sum();
    let capacity = crate::query::client::military_factory_capacity(&crate::query::RULES, w, owner);
    Ok(
        json!({"scope":"player","country":w.st.tags.get(c).map_or("", String::as_str),"alive":w.alive.get(c).copied().unwrap_or(false),"day":w.day,"date":aoww_core::sim::world_day::date(w),
        "player_revision":revision,"paused":true,
        "political_power_hundredths":w.politics.political_power.get(c).copied().unwrap_or(0),"manpower":w.pools.manpower.get(c).copied().unwrap_or(0),
        "command_power_hundredths":aoww_core::sim::country_overview::command_power(w, CountryId(owner)),"population":aoww_core::sim::country_overview::country_population(w, CountryId(owner)),
        "party_popularity":aoww_core::sim::country_overview::party_popularity(w, CountryId(owner)),"preferred_tactic":aoww_core::sim::country_overview::preferred_tactic(w, CountryId(owner)),
        "faction_influence":{"score":aoww_core::sim::faction_influence::faction_influence_score(w, CountryId(owner)),"ratio":aoww_core::sim::faction_influence::faction_influence_ratio(w, CountryId(owner)),"rank":aoww_core::sim::faction_influence::faction_influence_rank(w, CountryId(owner))},
        "medals":aoww_core::sim::country_overview::available_medals(w, CountryId(owner)).into_iter().map(|(index,id)|json!({"index":index,"id":id,"cost_hundredths":aoww_core::sim::unit_medals::unit_medal_cost(w, CountryId(owner),index as usize)})).collect::<Vec<_>>(),
        "air_volunteers":aoww_core::sim::air_volunteers::air_volunteer_rows(w, CountryId(owner)).into_iter().map(|r|json!({"wing":r.wing,"receiver":w.st.tags.get(r.receiver as usize).map_or("", String::as_str)})).collect::<Vec<_>>(),
        "research":research,"focus":focus,"production":{"assigned":assigned,"capacity":capacity,
            "free":(capacity as u64).saturating_sub(assigned),"lines":lines.len()},
        "event":event(w,owner,loc),"peace":diplomacy::peace_query(w,owner),
        "warnings":reward_warnings(w,owner,loc),"data_configuration_warnings":aoww_core::sim::data_configuration::data_configuration_warnings(w)}),
    )
}

/// The topics `query` answers, for error messages and the CLI help.
pub fn query_topics() -> &'static str {
    "research, focus, mios, mio_traits, mio_policies, energy, game_rules, production, production_conversions, events, divisions, armies, commanders, owned_provinces, army_groups, battle_plans, diplomacy, occupation, peace, warnings, navy, templates, training, recruitment, template_units, template_models, raid_targets, raid_leader_targets, raid_candidates, sea_refuel, construction, trade, air, airborne, air_recon, airport_fuel, fleets, parent_fleets, diplomacy_requests, aircraft_designs, naval_designs, doctrine_banks, lend_lease, licenses, special_projects, scientists, raids, intel_networks, intel_tokens, army_abilities, volunteers, faction_theaters, supply_hubs, unit_fuel, ship_fuel, logistics_buildings, intelligence, advisors, military_spirits, intelligence_coordination, agency_emblems, allied_battle_plans, operative_candidates, operatives, intel_operations, intel_visibility, operative_events, intel_operation_effects, operative_missions, operative_mission_choices, market_inventory, market_offers, market_contracts"
}

pub fn query(w: &World, owner: u16, revision: u64, q: &Query, loc: Option<&Loc>) -> Result<Value, String> {
    let c = country(w, owner)?;
    let limit = q.limit.unwrap_or(40);
    if !(1..=100).contains(&limit) || q.offset > 100_000 || q.search.chars().count() > 128 {
        return Err("query requires limit 1..100, offset <=100000 and search <=128 characters".into());
    }
    let label = |s: &str| loc.map_or_else(|| s.to_owned(), |l| l.resolve(s));
    let search = q.search.to_lowercase();
    let matches = |id: &str| search.is_empty() || id.to_lowercase().contains(&search) || label(id).to_lowercase().contains(&search);
    let rows: Vec<Value> = match q.topic.as_str() {
        "research" => {
            let current_research = w.research.current_research.get(c).map_or(&[][..], Vec::as_slice);
            w.st.tech.techs.iter().enumerate().filter(|(_,t)| matches(&t.id)).filter_map(|(i,t)| {
                let gate = aoww_core::sim::research_eligibility::research_eligibility(w, CountryId(owner),aoww_types::cast::to_u16(i));
                let busy = current_research.iter().flatten().any(|&(n,_,_)| n as usize == i);
                let available = gate == ResearchEligibility::Allowed && !busy;
                if q.available_only && !available { return None; }
                Some(json!({"id":t.id,"name":label(&t.id),"folder":t.folder,"available":available,
                    "reason":if busy { "AlreadyResearching".into() } else { format!("{gate:?}") },
                    "days":aoww_core::sim::research_eligibility::preview_research_days(w, CountryId(owner), aoww_types::cast::to_u16(i))}))
            }).collect()
        }
        "focus" => {
            let focus_current = w.focus.current.get(c).copied().flatten();
            let focus_done = w.focus.done.get(c).map_or(&[][..], Vec::as_slice);
            w.focus.tree.get(c).copied().flatten().and_then(|ti| w.st.focus.trees.get(ti)).map(|tree| tree.focuses.iter().enumerate()
                .filter(|(_,f)| matches(&f.id)).filter_map(|(i,f)| {
                    let available = focus_current.is_none() && aoww_core::sim::world_technology::focus_available(w, CountryId(owner),aoww_types::cast::to_u16(i));
                    if q.available_only && !available { return None; }
                    let gate = f.available.as_ref().map_or(Some(true),|s|aoww_core::script::conditions::trigger(w, s,owner));
                    Some(json!({"id":f.id,"name":label(&f.id),"available":available,"days":f.days,
                        "condition":gate,"completed":focus_done.get(i).copied().unwrap_or(false)}))
                }).collect()).unwrap_or_default()
        }
        "mios" => crate::query::economy_ui::mio_organizations(&crate::query::RULES, w, owner).into_iter()
            .filter(|r| matches(&r.summary.token) || matches(&r.name))
            .filter(|r| !q.available_only || r.summary.enabled).map(|r| {
                let mut row = json!(r);
                if let Some(obj) = row.as_object_mut() {
                    obj.insert("name".into(), json!(label(&r.name)));
                }
                row
            }).collect(),
        "mio_traits" | "mio_policies" => {
            let token = q.organization.as_deref().ok_or("organization is required")?;
            let values: Vec<Value> = if q.topic == "mio_traits" {
                crate::query::economy_ui::mio_traits(&crate::query::RULES, w, owner, token)?.into_iter().map(|r| json!(r)).collect()
            } else {
                crate::query::economy_ui::mio_policies(&crate::query::RULES, w, owner, token)?.into_iter().map(|r| json!(r)).collect()
            };
            values.into_iter().filter(|r| matches(r.get("token").and_then(|v| v.as_str()).unwrap_or("none")) || matches(r.get("name").and_then(|v| v.as_str()).unwrap_or("")))
                .filter(|r| !q.available_only || r.get("available").is_some_and(|v| v == true)).map(|mut row| {
                    let name = row.get("name").and_then(|v| v.as_str()).unwrap_or("").to_owned();
                    let resolved = if name.starts_with("ENGINE_") { loc.map_or_else(|| name.clone(), |l| l.text(&name)) } else { label(&name) };
                    if let Some(obj) = row.as_object_mut() {
                        obj.insert("organization".into(), json!(token));
                        obj.insert("name".into(), json!(resolved));
                    }
                    row
                }).collect()
        },
        "energy"=>vec![crate::query::client::energy_policy_view(&crate::query::RULES, w,owner)?],
        "game_rules"=>crate::query::client::game_rule_options(w).into_iter().map(|(rule,selected,options)|json!({"rule":rule,"selected":selected,"options":options})).collect(),
        "production" => w.production.production_lines.get(c).map_or(&[][..], Vec::as_slice).iter().filter(|l| matches(l.equipment_type.id())).map(|l| {
            let design = aoww_core::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(owner),l.design_id);
            json!({"line_id":l.id,"equipment":l.equipment_type.id(),"factories":l.factories,
                "efficiency_per_mille":l.efficiency,"design_id":l.design_id,
                "name":design.map_or_else(|| label(l.equipment_type.id()),|d|label(&d.name))})
        }).collect(),
        "production_conversions"=>w.production.production_lines.get(c).map_or(&[][..], Vec::as_slice).iter().filter(|l|matches(&l.id.to_string())).flat_map(|line| {
            crate::query::economy_ui::production_conversion_options(&crate::query::RULES, w,owner,line.id).into_iter().map(move |option|json!({"line_id":line.id,"source":option.source,"name":option.name,"stock":option.stock,"captured":option.captured,"selected":option.selected,"ic_cost_hundredths":option.ic_cost,"resources":option.resources}))
        }).collect(),
        "events" => event(w,owner,loc).into_iter().collect(),
        "divisions" | "armies" | "commanders" | "owned_provinces" => army::query(w,owner,q,&matches,&label),
        "army_groups" | "battle_plans" => strategy::query(w, owner, &q.topic, &matches),
        "diplomacy" => diplomacy::query(w,owner,q,&matches,&label),
        "occupation" => diplomacy::occupation_query(w, owner).into_iter().filter(|row| matches(&row.to_string())).collect(),
        "peace" => diplomacy::peace_query(w,owner),
        "warnings" => reward_warnings(w,owner,loc).into_iter().filter(|row| matches(row.get("keyword").and_then(|v| v.as_str()).unwrap_or(""))).collect(),
        "navy" => navy::query(w, owner).into_iter().filter(|row| matches(&row.to_string())).collect(),
        "templates" | "training" | "recruitment" | "template_units" | "template_models" => recruitment::query(w,owner,&q.topic)
            .into_iter().filter(|row| matches(&row.to_string())).collect(),
        "raid_targets" => crate::query::raids::targets(&crate::query::RULES, w, owner, q.raid_type.as_deref().ok_or("raid_type is required")?)?
            .into_iter().map(|province| json!({"province":province})).filter(|row| matches(&row.to_string())).collect(),
        "raid_leader_targets" => crate::query::raids::captured_leader_targets(&crate::query::RULES, w,owner,q.raid_type.as_deref().ok_or("raid_type is required")?)?
            .into_iter().map(|r|json!({"character":r.character,"capture_id":r.capture_id,"name":r.name,"province":r.province,"captor":r.captor}))
            .filter(|row|matches(&row.to_string())).collect(),
        "raid_candidates" => (match (q.target_leader,q.target_capture) {
            (Some(leader),Some(capture))=>crate::query::raids::captured_leader_candidates(&crate::query::RULES, w,owner,q.raid_type.as_deref().ok_or("raid_type is required")?,leader,capture)?,
            (None,None)=> {
                let raid_type=q.raid_type.as_deref().ok_or("raid_type is required")?;let target=q.target.ok_or("target is required")?;
                let mut rows=crate::query::raids::candidates(&crate::query::RULES, w,owner,raid_type,target)?;
                rows.extend(crate::query::raids::ship_candidates(&crate::query::RULES, w,owner,raid_type,target)?);rows
            },
            _=>return Err("target_leader and target_capture must be supplied together".into()),
        })
            .into_iter().filter(|r| !q.available_only || r.blocked.is_none())
            .map(|r| json!({"unit_kind":r.unit_kind,"unit":r.unit,"name":r.name,"source":r.source,"source_ship":r.source_ship,"blocked":r.blocked,
                "travel":r.travel.map(|t| json!({"distance_km":t.distance_km,"range_km":t.range_km,"speed_kmh":t.speed_kmh,"hours":t.hours})),
                "route":r.route.map(|p| json!({"mode":p.mode,"provinces":p.provinces,"current_province":p.current_province,"leg":p.leg,"remaining_km":p.remaining_km,"blocked":p.blocked}))}))
            .filter(|row| matches(&row.to_string())).collect(),
        "sea_refuel" | "construction" | "trade" | "air" | "airborne" | "air_recon" | "airport_fuel" | "fleets" | "parent_fleets" | "diplomacy_requests" | "aircraft_designs" | "naval_designs" | "doctrine_banks" | "lend_lease" | "licenses" | "special_projects" | "scientists" | "raids" | "intel_networks" | "intel_tokens" | "army_abilities" | "volunteers" | "faction_theaters"=> operations::query(w, owner, &q.topic)
            .into_iter().filter(|row| matches(&row.to_string())).collect(),
        "supply_hubs" | "unit_fuel" | "ship_fuel" | "logistics_buildings" | "intelligence" | "advisors" => administration::query(w, owner, &q.topic)
            .into_iter().filter(|row| matches(&row.to_string()))
            .filter(|row| !q.available_only || row.get("available").is_some_and(|v| v == true)).collect(),
        "military_spirits" => aoww_core::sim::military_spirits::military_spirit_options(w, CountryId(owner)).into_iter()
            .filter(|row| !q.available_only || row.reason.is_none())
            .map(|row| json!({"idea":row.id,"category":row.category,"branch":row.branch,"held":row.held,
                "cost_hundredths":row.cost_hundredths,"available":row.reason.is_none(),"reason":row.reason}))
            .filter(|row|matches(&row.to_string())).collect(),
        "intelligence_coordination" | "agency_emblems" | "allied_battle_plans" | "operative_candidates" | "operatives" | "intel_operations" | "intel_visibility" | "operative_events" | "intel_operation_effects" => intelligence::query(w, owner, q, loc)?
            .into_iter().filter(|row| matches(&row.to_string()))
            .filter(|row| !q.available_only || row.get("available").is_some_and(|v| v == true)).collect(),
        "operative_missions" | "operative_mission_choices" => operative_missions::query(w, owner, q)?
            .into_iter().filter(|row| matches(&row.to_string()))
            .filter(|row| !q.available_only || row.get("available").is_some_and(|v| v == true)).collect(),
        "market_inventory" | "market_offers" | "market_contracts" => market::query(w, owner, &q.topic)
            .into_iter().filter(|row| matches(&row.to_string()))
            .filter(|row| !q.available_only || row.get("available").is_some_and(|v| v == true) || row.get("can_cancel").is_some_and(|v| v == true)).collect(),
        _ => return Err(format!("unknown query topic; use {}", query_topics())),
    };
    let total = rows.len();
    let items: Vec<_> = rows.into_iter().skip(q.offset).take(limit).collect();
    let next = (q.offset.saturating_add(items.len()) < total).then_some(q.offset + items.len());
    Ok(json!({"scope":"player","player_revision":revision,"topic":q.topic,"items":items,"total":total,"next_offset":next}))
}
