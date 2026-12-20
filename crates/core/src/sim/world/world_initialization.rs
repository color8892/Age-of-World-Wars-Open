//! World initialization.
use super::{
    Arc, BuildingState, DEFAULT_TEMPLATES, DiplomacyState, DoctrineState, EquipmentState, FULL, FactionState, FocusState, GameData,
    LogisticsState, MapData, MioState, NONE, OccupationState, OpinionState, PlayerCommandJournal, PoolState, ProductionState, ProvKind,
    RAIL_NONE, ResearchState, ResourceState, SessionState, StateGrid, SubjectState, TrainingState, TransitState, WarMode, WeatherCondition,
    World, data_configuration, equipment_inventory, start,
};
use crate::sim::elections::initialize_elections;
use crate::sim::stress::{ForceScale, repeat_start_fleets, repeat_start_wings, scale_start_stock};
use crate::sim::world_map_state::reset_state_control_watch;
use aoww_world_init::{
    country,
    geography::{StartStates, start_states},
    military,
};
#[cfg(any(test, feature = "test-support"))]
use std::time::Instant;

#[path = "world_initialization/refresh.rs"]
mod refresh;
#[path = "world_initialization/static_data.rs"]
mod static_data;

pub fn new_world(map: Arc<MapData>, data: &GameData, war_mode: WarMode, div_scale: f64) -> World {
    new_world_with_forces(map, data, war_mode, div_scale, ForceScale::ONE)
}

/// [`new_world`] with the starting air and naval forces repeated: a
/// benchmark-only stress scenario (see [`ForceScale`]). No game rule reads the
/// multiplier, and [`ForceScale::ONE`] builds exactly [`new_world`]'s world.
pub fn new_world_with_forces(map: Arc<MapData>, data: &GameData, war_mode: WarMode, div_scale: f64, forces: ForceScale) -> World {
    #[cfg(any(test, feature = "test-support"))]
    let mut initialization_clock = Instant::now();
    let n = map.num_provinces();
    let nc = data.countries.len();
    let land: Vec<bool> = map.defs.iter().map(|d| d.kind == ProvKind::Land).collect();

    let StartStates { controller, infra, states, state_owner, occupation_rows, state_demilitarized, vp, per_country } =
        start_states(&map, nc, &data.states, &land);

    let (capital, start_vp) = start::capitals(&controller, &vp, nc);

    let wars = start::initial_wars(war_mode, data, &map, &controller, &land);

    let major = start::majors(&per_country);

    let (mut fighters, mut cas, mut bombers) = start::aircraft_stocks(data, &major, &per_country);
    let mut transports = start::transport_stock(data);
    let mut scouts = start::scout_stock(data);

    let (mut divisions, next_div_id, oob_templates) =
        start::divisions(data, &map, &controller, &land, &vp, &per_country, &major, div_scale);

    let conscription_law = data
        .countries
        .iter()
        .enumerate()
        .map(|(i, country)| {
            aoww_sim_personnel::initialization::starting_law(
                data.history.get(i).map_or(&[], |h| h.ideas.as_slice()),
                data.start_tables.get(&country.tag).and_then(|t| t.conscription),
            )
        })
        .collect();
    let manpower = vec![0; nc];

    let (max_fuel, fuel) = start::fuel_stocks(data, &major);

    let (mut ships, mut submarines, convoys) = start::naval_stocks(data, &states, &state_owner, &major);

    let st = static_data::StaticSeed { map, land, states, infra, vp, start_vp, major }.build(
        data,
        &controller,
        #[cfg(any(test, feature = "test-support"))]
        &mut initialization_clock,
    );
    #[cfg(any(test, feature = "test-support"))]
    {
        initialization_clock = crate::testkit::record_initialization_phase("static_copy", initialization_clock);
    }
    let ns = st.states.len();
    let alive = capital.iter().take(nc).map(|&c| c != u32::MAX).collect();
    let state_civ = st.states.iter().map(|s| s.civ).collect();
    let state_mil = st.states.iter().map(|s| s.mil).collect();
    let state_dock = st.states.iter().map(|s| s.dockyards).collect();
    let state_refinery = st.states.iter().map(|s| s.synthetic_refinery).collect();
    let state_extra_slots = st.states.iter().map(|s| s.extra_slots).collect();
    let state_dynamic_mods = vec![std::collections::BTreeSet::new(); ns];
    let guarantees = start::guarantees(data);
    let start::Alliances {
        overlord,
        autonomy_state,
        autonomy_freedom,
        autonomy_level_changed_day,
        autonomy_freedom_remainder,
        faction_leader,
    } = start::alliances(data);
    let tech_manual = vec![false; nc];
    let start::StartResearch {
        researched,
        research_slots,
        current_research,
        tech_research_speed,
        tech_factory_output,
        tech_civ_speed,
        tech_soft_attack,
        tech_hard_attack,
        tech_defense,
    } = start::research(data);
    // Initialize division templates, equipment stockpiles, and production lines per country
    let next_template_id = DEFAULT_TEMPLATES + oob_templates.iter().map(|t| aoww_types::cast::to_u32(t.len())).max().unwrap_or(0);
    let mil_per_country: Vec<u32> = per_country.iter().map(|p| aoww_types::cast::to_u32(p.0)).collect();
    let (templates, stockpiles, production_lines, next_line_id) = start::templates_stocks_lines(&st, data, oob_templates, &mil_per_country);
    for division in &mut divisions {
        let slot = usize::from(division.template_id);
        if slot < DEFAULT_TEMPLATES as usize
            && let Some(template) = templates.get(division.owner.index()).and_then(|row| row.get(slot))
        {
            division.kind = template.kind;
        }
    }

    let (state_air_base, mut air_wings, mut next_wing_id) =
        start::air_wings(&st, data, &state_owner, &capital, &fighters, &cas, &bombers, &transports, &scouts);
    let (mut fleets, mut next_fleet_id) = start::fleets(&st, &controller, &ships, &submarines);
    // Benchmark-only force multiplier, the identity at `ForceScale::ONE`: repeat the
    // wings and anonymous fleets just formed, and grow the pools that hold them.
    repeat_start_wings(&mut air_wings, &mut next_wing_id, forces.air);
    repeat_start_fleets(&mut fleets, &mut next_fleet_id, forces.navy);
    for stock in [&mut fighters, &mut cas, &mut bombers, &mut transports, &mut scouts] {
        scale_start_stock(stock, forces.air);
    }
    for stock in [&mut ships, &mut submarines] {
        scale_start_stock(stock, forces.navy);
    }

    // Historical non-core holdings start at INITIAL_HISTORY_COMPLIANCE (engine rule).
    let history_compliance = aoww_types::cast::f32_to_u16((st.defines.initial_history_compliance * 100.0).round().clamp(0.0, 10_000.0));
    let state_compliance: Vec<u16> = st
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let owner = state_owner.get(i).copied().unwrap_or(NONE);
            if owner == NONE {
                0
            } else if s.cores.binary_search(&owner).is_ok() {
                10_000
            } else {
                history_compliance
            }
        })
        .collect();
    let state_compliance_owner = state_owner.clone();
    let railway_start = st.rail_start.clone();
    let railway_adj = st.rail_adj.clone();
    let railway_levels = st.rail_level.clone();
    let railway_damage = vec![0; railway_levels.len()];
    let railway_controller_snapshot: Vec<u16> = controller.iter().map(|c| c.raw()).collect();
    let focus_tree = st.focus_tree.clone();
    let mut w = World {
        day: 0,
        controller,
        supply: vec![0; n],
        logistics: LogisticsState {
            transit: TransitState {
                transport_sorties: Vec::new(),
                paradrops: Vec::new(),
                lifts: Vec::new(),
                sailings: Vec::new(),
                landings: Vec::new(),
            },
            supply_demand: vec![0; n],
            supply_ratio: vec![1000; n],
            hub_supply: vec![0.0; n],
            train_need: vec![0.0; nc],
            railway_start,
            railway_adj,
            railway_levels,
            railway_damage,
            railway_conversion_cooldown: vec![0; n],
            hub_motorization: vec![0; n],
            hub_motorization_owner: vec![NONE; n],
            supply_network_cache: Default::default(),
            supply_fairness_runtime: Default::default(),
            hub_truck_allocations: Vec::new(),
            airport_fuel_buffers: Vec::new(),
            logistics_buildings: Vec::new(),
            unit_fuel_buffers: Vec::new(),
            unit_fuel_last_hour: None,
            repair_ship_fuel: Vec::new(),
            fuel_reach_epoch: 0,
            supply_rail_cache: Default::default(),
            truck_wear: Default::default(),
            train_inventory: vec![equipment_inventory::EquipmentLots::default(); nc],
            train_loss_carry: vec![0; nc],
            supply_disruption: vec![0; n],
            railway_spill_carry: vec![0; ns],
            railway_controller_snapshot,
            rail_connected: vec![RAIL_NONE; n],
        },
        combat: military::combat(n, nc),
        state_owner: state_owner.iter().map(|&o| aoww_types::CountryId(o)).collect(),
        occupation: OccupationState {
            state_compliance,
            state_resistance: vec![0; ns],
            state_resistance_target: vec![0; ns],
            state_resistance_boost: vec![0; ns],
            state_garrison_coverage: vec![0; ns],
            garrison_template: vec![0; nc],
            garrison_manpower: vec![0; nc],
            garrison_equipment: vec![[0; crate::sim::KINDS]; nc],
            default_occupation_law: vec![st.occupation_laws.default; nc],
            occupation_policies: Vec::new(),
            resistance_mods: Vec::new(),
            resistance_rules: Vec::new(),
            resistance_country: Vec::new(),
            occupation_runtime: crate::occupation_runtime::OccupationRuntime { states: occupation_rows, groups: None },
            country_collaboration: Vec::new(),
            state_compliance_growth_remainder: vec![0; ns],
            compliance_memory: Vec::new(),
            state_compliance_owner,
            garrison_last_loss_day: None,
        },
        resources: ResourceState {
            state_sabotage: vec![0; ns * 5],
            resource_sabotage: Vec::new(),
            refinery_rubber_bonus: vec![0; st.n_countries],
            state_resources: st.states.iter().map(|s| s.resources).collect(),
            timed_resource_changes: Vec::new(),
            resource_rights: Vec::new(),
        },
        buildings: BuildingState {
            infra_damage: vec![0; n],
            land_forts: st.land_forts.clone(),
            land_fort_damage: vec![0; n],
            coastal_forts: st.coastal_forts.clone(),
            state_air_base,
            state_anti_air: data.states.iter().map(|s| s.anti_air).collect(),
            state_radar: data.states.iter().map(|s| s.radar).collect(),
            state_civ,
            state_mil,
            state_civ_damage: vec![0; ns],
            state_mil_damage: vec![0; ns],
            state_dock,
            offsite_buildings: vec![[0; 3]; nc],
            state_refinery,
            infra_bonus: vec![0; n],
            infra_eff: Vec::new(),
            supply_drop: Vec::new(),
            local_supply: Vec::new(),
            state_extra_slots,
            catalog_buildings: Vec::new(),
            catalog_construction: Vec::new(),
            state_rocket_sites: data.states.iter().map(|s| s.rocket_site).collect(),
            state_energy_infrastructure: data.states.iter().map(|s| s.energy_infrastructure).collect(),
            state_industrial_infrastructure: data.states.iter().map(|s| s.industrial_infrastructure).collect(),
        },
        divisions,
        wars,
        war: military::war(&st),
        alive,
        capital: capital.iter().map(|&c| aoww_types::ProvinceId(c)).collect(),
        politics: country::politics(nc, &data.history),
        experience: military::experience(nc, data.defines.command_power_start),
        air: military::air(nc, air_wings, next_wing_id),
        pools: PoolState {
            fighters,
            cas,
            bombers,
            transports,
            scouts,
            ships,
            submarines,
            convoys,
            manpower,
            conscription_law,
            fuel,
            max_fuel,
        },
        naval: military::naval(nc, fleets, next_fleet_id),
        focus: FocusState {
            tree: focus_tree,
            tree_override: vec![None; nc],
            current: vec![None; nc],
            done: (0..nc).map(|_| Vec::new()).collect(),
            manual: vec![false; nc],
        },
        script_vars: country::script_vars(nc, &data.history, &st),
        diplomacy: DiplomacyState {
            subjects: SubjectState { overlord, autonomy_state, autonomy_freedom, autonomy_freedom_remainder, autonomy_level_changed_day },
            opinions: OpinionState { modifiers: Vec::new(), expiry: Vec::new(), started: Vec::new(), amounts: Vec::new(), decay_day: None },
            guarantees,
            factions: FactionState {
                leader: faction_leader,
                rules: vec![Vec::new(); nc],
                joined_day: vec![None; nc],
                kicked_until: Vec::new(),
                doctrine_sharing: Vec::new(),
                theaters: Vec::new(),
                initiative: vec![0.0; nc],
                mastery_sharing_month: None,
            },
            military_access: Vec::new(),
            non_aggression: Vec::new(),
            pending_diplomacy: Vec::new(),
            diplomacy_outcomes: Vec::new(),
            truces: Vec::new(),
            embargoes: Vec::new(),
            market_access: Vec::new(),
            relation_modifiers: Vec::new(),
            relation_boosts: Vec::new(),
            improved_opinion: Vec::new(),
        },
        strategic: military::strategic(nc),
        people: country::people(nc, &data.history, data.characters.characters.len(), &st),
        intel: country::intel(nc),
        production: ProductionState {
            mio: MioState { mios: Vec::new(), mio_research_teams: Vec::new(), mio_research_work: Vec::new() },
            production_manual: vec![false; nc],
            build_queue: vec![Vec::new(); nc],
            build_manual: vec![false; nc],
            production_lines,
            next_line_id,
        },
        training_state: TrainingState { training: vec![Vec::new(); nc], recruit_manual: vec![false; nc], templates, next_template_id },
        commerce: country::commerce(nc),
        research: ResearchState {
            doctrines: DoctrineState {
                doctrine_mastery_banks: Vec::new(),
                mastery_effects: Vec::new(),
                grand_doctrines: data.history.iter().map(|h| h.grand_doctrines.clone()).collect(),
                doctrine_progress: vec![Vec::new(); nc],
                completed_subdoctrines: vec![Vec::new(); nc],
            },
            researched,
            research_slots,
            current_research,
            research_bonuses: vec![Vec::new(); nc],
            tech_manual,
            tech_research_speed,
            tech_factory_output,
            tech_civ_speed,
            tech_soft_attack,
            tech_hard_attack,
            tech_defense,
        },
        event_queue: country::event_queue(nc),
        equipment: EquipmentState {
            stockpiles,
            train_stockpiles: vec![0; nc],
            captured: vec![[0i64; crate::sim::KINDS]; nc],
            equipment_designs: vec![Vec::new(); nc],
            named_inventory: equipment_inventory::NamedInventory::new(nc),
            equipment_policies: Vec::new(),
            equipment_conversions: Vec::new(),
            next_design_id: 1,
            template_locks: Vec::new(),
            country_template_locks: Vec::new(),
            equipment_deficits: Default::default(),
        },
        army_command: military::army_command(next_div_id),
        state_grid: StateGrid {
            state_eff: vec![FULL / 2; ns],
            state_cores: st.states.iter().map(|state| state.cores.clone()).collect(),
            state_population_growth: vec![0; ns],
            state_claims: vec![Vec::new(); ns],
            state_demilitarized,
            state_scorched: vec![false; ns],
            state_dynamic_mods,
            state_recruitment: vec![Default::default(); ns],
            direct_state_modifiers: vec![Default::default(); ns],
            province_modifiers: Vec::new(),
            state_control_watch: Vec::new(),
            weather: vec![WeatherCondition::Clear; n],
        },
        statecraft: country::statecraft(nc, data.decision_data.missions.len()),
        session: SessionState {
            human_country: None,
            player_command_journal: PlayerCommandJournal::default(),
            game_rules: Vec::new(),
            data_configuration: data_configuration::DataConfiguration { fingerprint: data.data_fingerprint.clone(), origin_verified: true },
        },
        st,
        countries: country::countries(nc),
    };
    #[cfg(any(test, feature = "test-support"))]
    {
        initialization_clock = crate::testkit::record_initialization_phase("dynamic_seed", initialization_clock);
    }
    refresh::refresh(&mut w, data, forces, war_mode);
    #[cfg(any(test, feature = "test-support"))]
    {
        crate::testkit::record_initialization_phase("initial_refresh", initialization_clock);
    }
    reset_state_control_watch(&mut w);
    initialize_elections(&mut w);
    w
}
