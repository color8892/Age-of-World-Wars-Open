//! Assemble the observer-independent snapshot from World and read-only rule queries.
use crate::view::Snapshot;
use aoww_types::CountryId;
use aoww_world::{KINDS, NONE, World, res, types::Battle};

/// Rule calculations stay in their owning modules. No global registration is needed.
pub struct SnapshotRules {
    pub military_factory_counts: fn(&World) -> Vec<u32>,
    pub country_color: fn(&World, CountryId) -> [u8; 3],
    pub country_ui_color: fn(&World, CountryId) -> [u8; 3],
    pub state_resource_deposits: fn(&World, usize) -> [i32; res::N],
    pub battles: fn(&World) -> Vec<Battle>,
    pub focus_available: fn(&World, CountryId, u16) -> bool,
    pub front_flags: fn(&World) -> Vec<bool>,
    pub land_production_weekly: fn(&World) -> Vec<[f64; KINDS]>,
}

pub fn assemble(w: &World, rules: &SnapshotRules) -> Snapshot {
    assemble_with_policy(w, rules, false)
}

// Only the caller knows whether the script host permits independent reads.
// Indexed collection preserves the correspondence between state IDs and rows.
fn resource_totals(w: &World, rules: &SnapshotRules, parallel_modifiers: bool) -> Vec<i32> {
    use rayon::prelude::*;
    let rows = 0..w.st.states.len();
    let total = |s| {
        let sum: i64 = (rules.state_resource_deposits)(w, s).into_iter().map(i64::from).sum();
        aoww_types::cast::to_i32(sum.clamp(i64::from(i32::MIN), i64::from(i32::MAX)))
    };
    if parallel_modifiers
        && aoww_types::parallel::QUERY_STATE_RESOURCES.open(rows.len())
        && rayon::current_thread_index().is_some()
        && (2..=8).contains(&rayon::current_num_threads())
    {
        rows.into_par_iter().with_min_len(32).map(total).collect()
    } else {
        rows.map(total).collect()
    }
}

pub fn assemble_with_policy(w: &World, rules: &SnapshotRules, parallel_modifiers: bool) -> Snapshot {
    let n = w.controller.len();
    let mut divisions = vec![0u32; n];
    let mut strength = vec![0u64; n];
    let mut org = vec![0u64; n];
    for d in &w.divisions {
        let p = d.loc as usize;
        if let Some(cnt) = divisions.get_mut(p) {
            *cnt += 1;
        }
        if let Some(st) = strength.get_mut(p) {
            *st += aoww_types::cast::to_u64(d.strength.max(0));
        }
        if let Some(o) = org.get_mut(p) {
            *o += aoww_types::cast::to_u64(d.org.max(0));
        }
    }
    let avg = |sum: &[u64]| -> Vec<u16> {
        sum.iter().zip(&divisions).map(|(&s, &c)| if c == 0 { 0 } else { (s / c as u64).min(1000) as u16 }).collect()
    };
    let mut factories = vec![(0i32, 0i32); w.st.n_countries];
    for (i, owner) in (0..w.state_owner.len()).map(|i| (i, aoww_world::state_holder(w, i))) {
        if owner != NONE
            && let Some(f) = factories.get_mut(owner as usize)
        {
            f.0 += w.buildings.state_civ.get(i).copied().unwrap_or(0);
            f.1 += w.buildings.state_mil.get(i).copied().unwrap_or(0);
        }
    }
    let nc = w.st.n_countries;
    for (f, military) in factories.iter_mut().zip((rules.military_factory_counts)(w)) {
        f.1 = aoww_types::cast::to_i32(military.min(i32::MAX as u32));
    }
    // State ownership, not occupation, determines the population displayed here.
    let mut country_population = vec![0i64; nc];
    for (state, owner) in w.state_owner.iter().take(w.st.states.len()).enumerate() {
        if let Some(population) = country_population.get_mut(owner.index()) {
            *population += aoww_world::helpers::state_population(w, state);
        }
    }
    let mut army_sum = vec![(0u32, 0u64); nc];
    for d in &w.divisions {
        if let Some(a) = army_sum.get_mut(d.owner.index()) {
            a.0 += 1;
            a.1 += aoww_types::cast::to_u64(d.strength.max(0));
        }
    }
    let army = army_sum.iter().map(|&(n, s)| (n, if n == 0 { 0 } else { aoww_types::cast::to_u32(s / n as u64) })).collect();
    let occupied_from =
        w.controller
            .iter()
            .zip(&w.st.orig_owner)
            .map(|(&c, &o)| {
                if o != c && o != NONE && w.alive.get(o.index()) == Some(&true) && w.wars.at_war(o.raw(), c.raw()) { o.raw() } else { NONE }
            })
            .collect();
    Snapshot {
        special_projects: None,
        raids: None,
        country_colors: (0..aoww_types::cast::to_u16(w.st.n_countries)).map(|c| (rules.country_color)(w, CountryId(c))).collect(),
        country_ui_colors: (0..aoww_types::cast::to_u16(w.st.n_countries)).map(|c| (rules.country_ui_color)(w, CountryId(c))).collect(),
        country_alive: w.alive.clone(),
        agencies: w.people.agency.clone(),
        player_event: None,
        player_event_choices: Vec::new(),
        operative_event: None,
        controller: w.controller.iter().map(|c| c.raw()).collect(),
        occupied_from,
        supply: w.supply.clone(),
        supply_demand: w.logistics.supply_demand.clone(),
        supply_ratio: w.logistics.supply_ratio.clone(),
        rail_connected: w.logistics.rail_connected.clone(),
        railway_start: w.logistics.railway_start.clone(),
        railway_adj: w.logistics.railway_adj.clone(),
        railway_levels: w.logistics.railway_levels.clone(),
        railway_damage: w.logistics.railway_damage.clone(),
        railway_conversion_cooldown: w.logistics.railway_conversion_cooldown.clone(),
        hub_motorization: w.logistics.hub_motorization.clone(),
        hub_motorization_owner: w.logistics.hub_motorization_owner.clone(),
        state_compliance: w.occupation.state_compliance.clone(),
        state_resistance: w.occupation.state_resistance.clone(),
        faction_leader: w.diplomacy.factions.leader.clone(),
        div_strength: avg(&strength),
        div_org: avg(&org),
        divisions,
        factories,
        capital: w.capital.iter().map(|c| c.raw()).collect(),
        wars: (0..aoww_types::cast::to_u16(nc)).map(|c| w.wars.count(c)).collect(),
        equipment: w.equipment.stockpiles.iter().map(|s| s[0]).collect(),
        ideas: w.politics.ideas.clone(),
        popularity: w.politics.popularity.clone(),
        country_population,
        ideology: w.politics.ideology.clone(),
        laws: Vec::new(),
        build_queue: Vec::new(),
        building_icon_frames: aoww_country::ai::BuildingKind::ALL
            .into_iter()
            .map(|kind| (kind, w.st.buildings.defs.get(kind.vanilla_id()).map_or(kind.icon_frame(), |d| d.icon_frame)))
            .collect(),
        build_repairable: 0,
        build_free: 0,
        equipment_need: [0; KINDS],
        equipment_need_field: [0; KINDS],
        equipment_need_training: [0; KINDS],
        decisions: Vec::new(),
        decision_costs: Default::default(),
        selectable_missions: Vec::new(),
        targeted_active: Vec::new(),
        targeted_offers: Vec::new(),
        advisor_costs: Default::default(),
        advisor_slots: Vec::new(),
        defined_texts: Default::default(),
        resources: [(0, 0, 0, 0, 0.0); res::N],
        state_resource_totals: resource_totals(w, rules, parallel_modifiers),
        trade_offers: Vec::new(),
        trades: Vec::new(),
        res_units: [8; res::N],
        res_convoys: [0.1; res::N],
        trade_sea: Vec::new(),
        trade_convoy_free: 0.0,
        civs: (0, 0),
        dockyards: 0,
        diplo: Vec::new(),
        justify_ready: None,
        training: Vec::new(),
        researched: w.research.researched.clone(),
        research_slots: w.research.research_slots.clone(),
        current_research: w.research.current_research.clone(),
        research_speed: w.research.tech_research_speed.iter().zip(&w.countries.country_mods).map(|(t, m)| t + m.research_speed).collect(),
        research_player: None,
        research_eligibility: Vec::new(),
        research_preview_days: Vec::new(),
        research_bonus_desc: Vec::new(),
        output_mult: w
            .research
            .tech_factory_output
            .iter()
            .zip(&w.countries.country_mods)
            .map(|(t, m)| 1.0 + t + m.factory_output + m.factory_powered_output)
            .collect(),
        army,
        battles: (rules.battles)(w),
        political_power: w.politics.political_power.clone(),
        army_experience: w.experience.army_experience.clone(),
        command_power: w.experience.command_power.clone(),
        stability: w.politics.stability.clone(),
        war_support: w.politics.war_support.clone(),
        fighters: w.pools.fighters.clone(),
        cas: w.pools.cas.clone(),
        ships: w.pools.ships.clone(),
        submarines: w.pools.submarines.clone(),
        convoys: w.pools.convoys.clone(),
        manpower: w.pools.manpower.clone(),
        fuel: w.pools.fuel.clone(),
        max_fuel: w.pools.max_fuel.clone(),
        conscription_law: w.pools.conscription_law.clone(),
        focus_current: w.focus.current.clone(),
        focus_done: w.focus.done.clone(),
        focus_allowed: (0..nc)
            .map(|c| {
                let n = w.focus.tree.get(c).copied().flatten().and_then(|t| w.st.focus.trees.get(t)).map_or(0, |t| t.focuses.len());
                if w.focus.manual.get(c).copied().unwrap_or(false) {
                    (0..aoww_types::cast::to_u16(n))
                        .map(|f| (rules.focus_available)(w, CountryId(aoww_types::cast::to_u16(c)), f))
                        .collect()
                } else {
                    Vec::new()
                }
            })
            .collect(),
        front: (rules.front_flags)(w),
        units: w
            .divisions
            .iter()
            .map(|d| crate::view::Unit {
                id: d.id,
                owner: d.owner.raw(),
                loc: d.loc,
                kind: d.kind,
                directive: d.directive,
                template_id: d.template_id,
                order: d.order,
                manual: d.manual,
                front: d.front.raw(),
                strength: aoww_types::cast::to_u16(d.strength.clamp(0, 1000)),
                org: aoww_types::cast::to_u16(d.org.clamp(0, 1000)),
            })
            .collect(),
        tension: w.statecraft.world_tension.tension,
        weather: w.state_grid.weather.clone(),
        land_forts: w.buildings.land_forts.clone(),
        coastal_forts: w.buildings.coastal_forts.clone(),
        stockpiles: w.equipment.stockpiles.clone(),
        train_stockpiles: w.equipment.train_stockpiles.clone(),
        train_need: w.logistics.train_need.clone(),
        production_lines: w.production.production_lines.clone(),
        land_production_weekly: (rules.land_production_weekly)(w),
        templates: w.training_state.templates.clone(),
        air_wings: w.air.wings.clone(),
        state_air_base: w.buildings.state_air_base.clone(),
        zone_air_superiority: w.war.zones.air_superiority.clone(),
        fleets: w.naval.fleet_registry.fleets.clone(),
        zone_naval_supremacy: w.war.zones.naval_supremacy.clone(),
    }
}
