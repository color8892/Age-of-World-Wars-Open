//! Simulation queries and snapshot construction, independent of the application runner.

use crate::view::Snapshot;
use aoww_types::CountryId;
use aoww_world::World;

pub use aoww_world::event_from_state;

mod army;
pub use army::army_panel;
pub mod airport_fuel;
pub mod app;
pub mod army_abilities;
pub mod catalog_construction;
pub mod client;
pub mod designers;
pub mod economy_ui;
pub mod government;
pub mod intel_counts;
pub mod logistics;
pub mod market_ui;
pub mod naval_designer;
pub mod naval_invasion;
pub mod naval_policy;
pub mod operative_events;
pub mod operative_missions;
pub mod paradrop;
pub mod presentation;
pub mod production_licenses;
pub mod raids;
pub mod special_projects;
pub mod state_details;

/// `take_snapshot`, plus what only the player's panels need (the law
/// options, which evaluate triggers) for `player`, if any.
/// This read-only projection includes the pending event, but leaves event
/// choices, active targeted decisions and targeted offers empty. The desktop
/// client adds these script-dependent rows in `take_live_snapshot`.
pub fn take_snapshot_for(bindings: &crate::Bindings, w: &World, player: Option<u16>) -> Snapshot {
    let mut snap = take_snapshot(bindings, w);
    if let Some(p) = player.filter(|&p| (p as usize) < w.st.n_countries) {
        snap.special_projects = Some(special_projects::panel(bindings, w, p));
        snap.raids = Some(raids::panel(bindings, w, p));
        snap.player_event = w.event_queue.player_events.get(p as usize).and_then(|q| q.front()).copied();
        snap.operative_event = operative_events::player_operative_event(bindings, w, p);
        snap.laws = (bindings.law_options)(w, CountryId(p));
        let economy = aoww_sim_economy::trade::economy(w, bindings.economy);
        let civ = economy.get(p as usize).map_or(0, |e| e.1);
        let alloc = (bindings.build_allocation)(w, p, civ);
        snap.build_free = (bindings.construction_free_factories)(w, p, civ);
        (snap.equipment_need_field, snap.equipment_need_training) =
            aoww_sim_economy::trade::equipment_need_breakdown(w, aoww_types::CountryId(p));
        snap.equipment_need = std::array::from_fn(|k| {
            snap.equipment_need_field.get(k).copied().unwrap_or(0) + snap.equipment_need_training.get(k).copied().unwrap_or(0)
        });
        snap.defined_texts =
            w.st.decision_data
                .defined_texts
                .iter()
                .filter_map(|(name, texts)| {
                    let key = texts.iter().find(|(t, _)| t.as_ref().is_none_or(|t| (bindings.trigger)(w, t, p) == Some(true)))?;
                    Some((name.clone(), key.1.clone()))
                })
                .collect();
        snap.decision_costs = (0..aoww_types::cast::to_u16(w.st.decision_data.decisions.len()))
            .filter_map(|d| {
                aoww_sim_politics::decision_lifecycle::decision_numbers(w, bindings.politics, CountryId(p), d).map(|(cost, _, _)| (d, cost))
            })
            .collect();
        snap.decisions = (0..aoww_types::cast::to_u16(w.st.decision_data.decisions.len()))
            .filter_map(|d| (bindings.decision_state)(w, CountryId(p), d).map(|(s, days)| (d, s, days)))
            .collect();
        snap.selectable_missions = w
            .statecraft
            .missions
            .active_missions
            .get(p as usize)
            .into_iter()
            .flatten()
            .filter_map(|am| {
                let def = w.st.decision_data.missions.get(am.mission_idx as usize)?;
                def.selectable.then(|| {
                    (
                        am.mission_idx,
                        am.days_left,
                        aoww_sim_politics::decision_lifecycle::mission_completion_eligibility(
                            w,
                            bindings.politics,
                            CountryId(p),
                            am.mission_idx,
                        ),
                    )
                })
            })
            .collect();
        snap.advisor_slots = (bindings.advisor_slots)(w, CountryId(p)).into_iter().map(|(s, h, c)| (s.to_owned(), h, c)).collect();
        snap.advisor_costs = snap
            .advisor_slots
            .iter()
            .flat_map(|(_, _, candidates)| candidates)
            .filter_map(|&(ci, ai)| {
                let role = w.people.character_data.characters.get(ci as usize)?.advisors.get(ai as usize)?;
                Some(((ci, ai), (bindings.advisor_cost)(w, CountryId(p), role)))
            })
            .collect();
        // The trade panel: the player's books, the market and its own deals.
        let production = aoww_sim_economy::trade::resource_production(w, bindings.economy);
        for r in 0..aoww_data::resources::N {
            if let Some(slot) = snap.resources.get_mut(r) {
                *slot = (
                    production.get(p as usize).and_then(|row| row.get(r)).copied().unwrap_or(0),
                    w.commerce.trade.res_imported.get(p as usize).and_then(|row| row.get(r)).copied().unwrap_or(0),
                    w.commerce.trade.res_exported.get(p as usize).and_then(|row| row.get(r)).copied().unwrap_or(0),
                    w.commerce.trade.res_need.get(p as usize).and_then(|row| row.get(r)).copied().unwrap_or(0),
                    w.commerce.trade.res_shortage.get(p as usize).and_then(|row| row.get(r)).copied().unwrap_or(0.0),
                );
            }
        }
        snap.trade_offers = offers_from_production(bindings, w, p, &production);
        snap.trades = w.commerce.trade.trades.get(p as usize).into_iter().flatten().map(|t| (t.seller, t.res, t.factories)).collect();
        snap.res_units = core::array::from_fn(|r| aoww_sim_economy::trade::units_per_deal(w, r));
        snap.res_convoys = w.st.resource_data.convoys;
        snap.trade_sea = (0..aoww_types::cast::to_u16(w.st.n_countries))
            .map(|c| c != p && !aoww_sim_economy::trade::land_connected_cached(w, p, c))
            .collect();
        let convoys_used: f32 = w
            .commerce
            .trade
            .trades
            .get(p as usize)
            .into_iter()
            .flatten()
            .filter(|t| t.sea)
            .map(|t| aoww_sim_economy::trade::deal_convoy_need(w, bindings.economy, aoww_types::CountryId(p), t) * t.factories as f32)
            .sum();
        snap.trade_convoy_free = w.pools.convoys.get(p as usize).copied().unwrap_or(0) as f32 - convoys_used;
        snap.civs = (aoww_sim_economy::trade::free_civs(w, bindings.economy, p, civ), civ);
        snap.dockyards = (0..w.state_owner.len())
            .filter(|&s| aoww_world::state_holder(w, s) == p)
            .map(|s| w.buildings.state_dock.get(s).copied().unwrap_or(0))
            .sum();
        snap.diplo = (0..aoww_types::cast::to_u16(w.st.n_countries)).map(|t| (bindings.diplo_status)(w, CountryId(p), t)).collect();
        snap.justify_ready =
            w.statecraft.war_goals.justifying.get(p as usize).copied().flatten().map(|(t, ready)| (t, ready.saturating_sub(w.day)));
        snap.build_queue = w
            .production
            .build_queue
            .get(p as usize)
            .into_iter()
            .flatten()
            .zip(alloc)
            .map(|(q, f)| {
                (
                    q.state,
                    q.kind,
                    q.progress as f32 / aoww_sim_politics::special_projects::construction_project_cost(w, p, q) as f32,
                    f,
                    q.repair,
                    q.province,
                    q.target_province,
                )
            })
            .collect();
        snap.build_repairable = (bindings.unqueued_repair_levels)(w, p);
        let units = &w.st.unit_data;
        let ts = w.training_state.templates.get(p as usize).map_or(&[][..], Vec::as_slice);
        snap.training = w
            .training_state
            .training
            .get(p as usize)
            .into_iter()
            .flatten()
            .map(|t| {
                let (need, days) = ts
                    .get(t.template_id as usize)
                    .map_or(([0; aoww_logistics::lots::KINDS], 90), |x| (x.equipment_costs_from(units), x.training_days(units)));
                let total: i64 = need.iter().sum();
                let have: i64 = t.equipment.iter().sum();
                (
                    t.template_id,
                    t.days_left,
                    days,
                    if total == 0 { 1.0 } else { have as f32 / total as f32 },
                    t.started,
                    t.priority,
                    t.deploy_state,
                )
            })
            .collect();
        let num_techs = w.st.tech.techs.len();
        let mut eligibilities = Vec::with_capacity(num_techs);
        let mut preview_days = Vec::with_capacity(num_techs);
        let mut bonus_descs = Vec::with_capacity(num_techs);
        for t in 0..aoww_types::cast::to_u16(num_techs) {
            let elig = aoww_sim_politics::research_eligibility::research_eligibility(w, bindings.politics, CountryId(p), t);
            let days = if elig == aoww_sim_politics::research_eligibility::ResearchEligibility::Allowed {
                aoww_sim_politics::research_eligibility::preview_research_days(w, bindings.politics, CountryId(p), t)
            } else {
                None
            };
            let bonus = if elig == aoww_sim_politics::research_eligibility::ResearchEligibility::Allowed {
                aoww_sim_politics::research_eligibility::preview_research_bonus_desc(w, bindings.politics, CountryId(p), t)
            } else {
                None
            };
            eligibilities.push(elig);
            preview_days.push(days);
            bonus_descs.push(bonus);
        }
        snap.research_player = Some(p);
        snap.research_eligibility = eligibilities;
        snap.research_preview_days = preview_days;
        snap.research_bonus_desc = bonus_descs;
    }
    snap
}

/// What every country still offers to `viewer` on the market: its laws' export share of
/// production (plus a subject's kept-back share for its overlord), minus what the kept manual
/// contracts take. They are served first, as in `World::trade` and `World::add_trade`; the
/// AI's deals are re-picked after them, so they do not count here.
pub fn trade_offers(bindings: &crate::Bindings, w: &World, viewer: u16) -> Vec<[i32; aoww_data::resources::N]> {
    let production = aoww_sim_economy::trade::resource_production(w, bindings.economy);
    offers_from_production(bindings, w, viewer, &production)
}

fn offers_from_production(
    bindings: &crate::Bindings,
    w: &World,
    viewer: u16,
    production: &[[i32; aoww_data::resources::N]],
) -> Vec<[i32; aoww_data::resources::N]> {
    let (mut offers, mut extra) = aoww_sim_economy::trade::market_offers(w, bindings.economy, production);
    aoww_sim_economy::trade::serve_manual_contracts(w, bindings.economy, &mut offers, &mut extra);
    for s in 0..w.st.n_countries {
        if aoww_world::master(w, aoww_types::cast::to_u16(s)) == Some(viewer)
            && let (Some(dst_row), Some(src_row)) = (offers.get_mut(s), extra.get(s))
        {
            for r in 0..aoww_data::resources::N {
                if let (Some(d), Some(&x)) = (dst_row.get_mut(r), src_row.get(r)) {
                    *d += x;
                }
            }
        }
    }
    offers
}

pub fn take_snapshot(bindings: &crate::Bindings, w: &World) -> Snapshot {
    crate::model::snapshot::assemble_with_policy(w, &bindings.snapshot, bindings.economy.independent_modifier_reads())
}

pub mod lend_lease_ui;

pub mod air_recovery;

pub mod naval_organization;
