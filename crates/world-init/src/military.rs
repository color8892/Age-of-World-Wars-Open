use aoww_country::experience::ExperienceState;
use aoww_world::types::{AirWing, Fleet, UNREACHED};
use aoww_world::{
    AirServiceState, AirState, ArmyCommandState, CombatScratch, ConflictState, FleetRegistry, NO_HOP, NONE, NavalState,
    SpecialProjectState, Static, StrategicWeaponsState, TacticsState, WarState, ZoneState,
};
use std::collections::{BTreeMap, HashMap};

pub fn combat(n: usize, nc: usize) -> CombatScratch {
    CombatScratch {
        tactics: TacticsState { land_tactics: vec![None; n], enabled_tactics: vec![Default::default(); nc] },
        prov_str: vec![0; n],
        prov_def: vec![0; n],
        div_start: vec![0; n + 1],
        div_list: Vec::new(),
        div_fill: vec![0; n + 1],
        dmg_org: Vec::new(),
        dmg_str: Vec::new(),
        dmg_carry: Vec::new(),
        prov_divs: vec![0; n],
        prov_divs_next: vec![0; n],
        front: vec![0; n],
        front_len: 0,
        in_front: vec![false; n],
        controller_alt: vec![aoww_types::CountryId(NONE); n],
        advance: [vec![NO_HOP; n], vec![NO_HOP; n]],
        order_fields: Vec::new(),
        pressure: vec![0; n],
        land_aa_receipts: Vec::new(),
        incoming: vec![0; n],
        field: vec![UNREACHED; n],
        prov_entrench: vec![0u8; n],
    }
}

pub fn war(st: &Static) -> WarState {
    let nc = st.n_countries;
    WarState {
        conflicts: ConflictState {
            civil_wars: Vec::new(),
            civil_war_targets: Vec::new(),
            border_wars: Vec::new(),
            active_raids: Vec::new(),
            raid_history: Vec::new(),
            next_raid_id: 1,
        },
        zones: ZoneState {
            air_superiority: vec![None; st.num_air_zones],
            cas: vec![vec![0; nc]; st.num_air_zones],
            bombers: vec![vec![0; nc]; st.num_air_zones],
            naval_supremacy: vec![None; st.num_sea_zones],
            naval_presence: vec![vec![0; nc]; st.num_sea_zones],
            raiders: vec![vec![0; nc]; st.num_sea_zones],
            escorts: vec![vec![0; nc]; st.num_sea_zones],
        },
        war_coalitions: Default::default(),
        war_log: Vec::new(),
        peace_conference: false,
        peace_pending: Vec::new(),
        war_contribution: Vec::new(),
        war_capture_credit: Vec::new(),
        peace_capitulated: vec![false; nc],
        war_since: vec![u32::MAX; nc],
        war_goal_origins: Vec::new(),
    }
}

pub fn army_command(next_div_id: u32) -> ArmyCommandState {
    ArmyCommandState {
        next_div_id,
        armies: Vec::new(),
        next_army_id: 1,
        army_groups: Vec::new(),
        next_army_group_id: 1,
        battle_plans: Vec::new(),
        next_plan_id: 1,
        front_line: Vec::new(),
        preferred_tactics: Vec::new(),
        ai_airborne_operations: Default::default(),
        army_ability_activations: Vec::new(),
        land_reserve_front: Vec::new(),
        land_reserve_battles: Vec::new(),
        army_hq_deployments: Vec::new(),
        volunteer_deployments: Vec::new(),
        next_faction_theater_id: 1,
        theater_mastery_carry: Vec::new(),
        theatre_distance_cache: HashMap::new(),
    }
}

pub fn naval(nc: usize, fleets: Vec<Fleet>, next_fleet_id: u32) -> NavalState {
    NavalState {
        fleet_registry: FleetRegistry { next_naval_work_id: 1, fleets, next_fleet_id },
        air_recon_spots: Vec::new(),
        air_recon_last_hour: None,
        invasions: Vec::new(),
        progress: vec![[0, 0, 0]; nc],
        search_runtime: Default::default(),
        fuel_activity: Vec::new(),
        designs: vec![Vec::new(); nc],
        historical_designs: vec![Vec::new(); nc],
        history_start_day: None,
        name_reservations: Vec::new(),
        mastery_last_hour: None,
        port_repair_policies: BTreeMap::new(),
        fleet_repair_policies: BTreeMap::new(),
        fleet_aggression: BTreeMap::new(),
        strength_observations: Vec::new(),
        repair_returns: BTreeMap::new(),
        transfer_voyages: BTreeMap::new(),
        hold_orders: BTreeMap::new(),
        refit_voyages: BTreeMap::new(),
        repair_return_last_hour: None,
        runtime: Default::default(),
        fleets: Default::default(),
        battles: Vec::new(),
        work: Vec::new(),
        equipment_snapshots: std::collections::BTreeMap::new(),
        engagements: std::collections::BTreeMap::new(),
        repair_limits: vec![u32::MAX; nc],
        repair_paused: Default::default(),
        dockyards_used: vec![0; nc],
        organization: Default::default(),
        condition_runtime: Default::default(),
        support_runtime: Default::default(),
        mine_runtime: Default::default(),
        navigation_runtime: Default::default(),
        ai_naval_staging: Vec::new(),
        sea_shipments: Vec::new(),
        sea_supply_shipments: Vec::new(),
        sea_refuel_runtime: Default::default(),
        sea_supply_day: u32::MAX,
        sea_supply_funded: Vec::new(),
        sailing_routes: std::collections::BTreeMap::new(),
        sea_trade_routes: std::collections::HashMap::new(),
        carrier_air_wings: Vec::new(),
        carrier_battle_decks: Vec::new(),
        carrier_recoveries: Vec::new(),
        naval_search_stats_cache: Default::default(),
        naval_design_fuel: Default::default(),
        composed_designs: Default::default(),
        navy_leader_progress: Vec::new(),
        generated_navy_leaders: Vec::new(),
        navy_role_grants: Vec::new(),
        navy_role_grant_timers: Vec::new(),
        navy_role_removals: Vec::new(),
    }
}

pub fn air(nc: usize, air_wings: Vec<AirWing>, next_wing_id: u32) -> AirState {
    AirState {
        air_service: AirServiceState {
            aircraft_service: Default::default(),
            aircraft_design_profiles: Vec::new(),
            next_wing_id,
            aces: Vec::new(),
        },
        experience: vec![0; nc],
        recon_intel: Vec::new(),
        recon_spots: Vec::new(),
        supply_drops: Vec::new(),
        invasions: Vec::new(),
        wing_experience: Vec::new(),
        wing_flights: Vec::new(),
        hour_runtime: Default::default(),
        fuel_carry: vec![0; nc],
        wings: air_wings,
        wing_names: Vec::new(),
        reinforcement: Vec::new(),
        air_volunteers: Vec::new(),
        bombing_runtime: Default::default(),
        airborne_runtime: Default::default(),
    }
}

pub fn strategic(nc: usize) -> StrategicWeaponsState {
    StrategicWeaponsState {
        special_projects: SpecialProjectState {
            sp_breakthrough: Vec::new(),
            sp_scientists: Vec::new(),
            sp_facilities: Vec::new(),
            sp_projects: Vec::new(),
            sp_ctx: None,
            sp_support: Vec::new(),
        },
        nuclear_stock: vec![[0; 2]; nc],
        nuclear_reactors: Vec::new(),
        nuclear_production: vec![Default::default(); nc],
        nuclear_strikes: Vec::new(),
        nuclear_history: Vec::new(),
        nuclear_building_damage: Vec::new(),
        missile_lend_lease_origins: Vec::new(),
        missile_stock: vec![BTreeMap::new(); nc],
        sam_defence_launchers: Vec::new(),
        sam_defence_policies: Vec::new(),
        sam_interception_attempts: Vec::new(),
        missile_launchers: Vec::new(),
        missile_strikes: Vec::new(),
        missile_history: Vec::new(),
        next_nuclear_strike_id: 1,
        next_missile_launcher_id: 1,
        next_missile_strike_id: 1,
    }
}

pub fn experience(nc: usize, command_power_start: i32) -> ExperienceState {
    ExperienceState {
        army_experience: vec![0; nc],
        navy_experience: vec![0; nc],
        branch_experience_carry: vec![[0; 2]; nc],
        army_training_xp_carry: vec![0; nc],
        army_training_divisions: vec![0; nc],
        command_power: vec![command_power_start; nc],
        unit_mastery_daily: Vec::new(),
    }
}
