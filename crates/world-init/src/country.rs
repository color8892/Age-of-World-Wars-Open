use aoww_country::{
    decisions::DecisionState,
    missions::MissionState,
    politics::{Ideology, PoliticsState},
    tech_sharing::TechSharingState,
};
use aoww_data::world_data::{CountryHistory, PARTIES};
use aoww_diplomacy::{tension::WorldTensionState, wargoals::WargoalBook};
use aoww_economy::trade::TradeState;
use aoww_intel::lifecycle::OperativeLifecycle;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_world::state::intelligence_coordination::{IntelligenceCoordination, IntelligenceCountrySettings};
use aoww_world::{
    Commerce, CountryRuntime, EquipmentMarketState, EventQueueState, ExileState, IntelState, LendLeaseState, NONE, PeopleState,
    ScriptVarState, Statecraft, Static, TargetedDecisionState, WarGoalState, res,
};
use std::collections::VecDeque;

pub fn countries(nc: usize) -> CountryRuntime {
    CountryRuntime {
        elections: vec![Default::default(); nc],
        tension_generated: vec![0i32; nc],
        power_balance: vec![None; nc],
        power_balance_state: vec![None; nc],
        equipment_rewards: Vec::new(),
        energy_priorities: vec![None; nc],
        country_dynamic_mods: vec![std::collections::BTreeSet::new(); nc],
        vp_extra: Vec::new(),
        country_mods: vec![Default::default(); nc],
        catalog_modifier_control: Default::default(),
        template_combat: Vec::new(),
        line_costs: vec![[[0; res::N]; EquipmentType::ALL.len()]; nc],
        construction: vec![Default::default(); nc],
        design_template_bonuses: Vec::new(),
        next_design_template_bonus_id: 1,
        faction_influence_added: vec![0; nc],
        weekly_bombed: vec![0; nc],
        weekly_convoys_lost: vec![0; nc],
        bombing_war_score: Vec::new(),
        dynamic_original: vec![NONE; nc],
        dynamic_reserved: vec![false; nc],
        trickle_carry: vec![0; nc],
    }
}

pub fn politics(nc: usize, history: &[CountryHistory]) -> PoliticsState {
    assert_eq!(history.len(), nc, "country history must match the roster");
    PoliticsState {
        political_power: vec![0; nc],
        stability: history.iter().map(|h| aoww_types::cast::f64_to_i32(h.stability.unwrap_or(0.5) * 1000.0)).collect(),
        war_support: history.iter().map(|h| aoww_types::cast::f64_to_i32(h.war_support.unwrap_or(0.5) * 1000.0)).collect(),
        ideology: history.iter().map(|h| Ideology::parse(h.ruling_party.as_deref())).collect(),
        popularity: history
            .iter()
            .map(|h| {
                h.popularity.unwrap_or_else(|| {
                    // Unknown: all support for the ruling party.
                    let mut p = [0.0; 4];
                    let i = PARTIES.iter().position(|&x| Some(x) == h.ruling_party.as_deref()).unwrap_or(3);
                    if let Some(slot) = p.get_mut(i) {
                        *slot = 1.0;
                    }
                    p
                })
            })
            .collect(),
        cosmetic_tags: history.iter().map(|h| h.cosmetic_tag.clone()).collect(),
        ideas: history.iter().map(|h| h.ideas.clone()).collect(),
        legitimacy: vec![0; nc],
        timed_ideas: Vec::new(),
    }
}

pub fn people(nc: usize, history: &[CountryHistory], characters: usize, st: &Static) -> PeopleState {
    assert_eq!(history.len(), nc, "country history must match the roster");
    PeopleState {
        exile: ExileState {
            air_wings: Vec::new(),
            veteran_manpower: vec![0; nc],
            hosts: vec![None; nc],
            manpower_gained: vec![0; nc],
            leader_levels: vec![0; nc],
            escapes: Vec::new(),
        },
        captured_army_leaders: Vec::new(),
        next_army_capture_id: 1,
        leader_progress: Vec::new(),
        generated_leaders: Vec::new(),
        leader_roles: Vec::new(),
        traits_added: Default::default(),
        traits_removed: Default::default(),
        characters: history.iter().map(|h| h.recruited_characters.iter().cloned().collect()).collect(),
        character_flags: vec![std::collections::BTreeSet::new(); characters],
        country_leaders: history.iter().map(|h| h.leader.clone()).collect(),
        leader_roster: history.iter().map(|h| h.roster.clone()).collect(),
        unit_medals_awarded: Vec::new(),
        agency: vec![None; nc],
        character_data: st.character_data.clone(),
        attaches: Vec::new(),
        advisor_role_traits: Vec::new(),
        leader_role_expiries: Vec::new(),
        leader_sickness: Default::default(),
        timed_unit_leader_traits: Vec::new(),
    }
}

pub fn intel(nc: usize) -> IntelState {
    IntelState {
        recruitment: Default::default(),
        operative_lifecycle: OperativeLifecycle::default(),
        preparation: Default::default(),
        operative_mission_state: Default::default(),
        operative_event_state: Default::default(),
        source_pools: Vec::new(),
        effects: Default::default(),
        network_state: Default::default(),
        coordination: IntelligenceCoordination { countries: vec![IntelligenceCountrySettings::default(); nc], ..Default::default() },
    }
}

pub fn statecraft(nc: usize, missions: usize) -> Statecraft {
    Statecraft {
        missions: MissionState::new(nc, missions),
        decisions: DecisionState::new(nc),
        war_goals: WarGoalState { wargoals: vec![Vec::new(); nc], wargoal_book: WargoalBook::new(nc), justifying: vec![None; nc] },
        targeted: TargetedDecisionState {
            active: vec![Vec::new(); nc],
            runtime: vec![Vec::new(); nc],
            taken: vec![Vec::new(); nc],
            cooldowns: vec![Vec::new(); nc],
            uses: vec![Vec::new(); nc],
        },
        tech_sharing: TechSharingState::new(nc),
        world_tension: WorldTensionState { tension: 0, tension_log: Vec::new() },
    }
}

pub fn commerce(nc: usize) -> Commerce {
    Commerce {
        trade: TradeState::new(nc),
        lend_lease: LendLeaseState {
            lend_lease_origins: Vec::new(),
            named_lend_lease_xp_carry: Vec::new(),
            lend_leases: Vec::new(),
            lend_lease_shipments: Vec::new(),
        },
        equipment_market: EquipmentMarketState {
            licenses: Vec::new(),
            production_licensing: Default::default(),
            equipment_offers: Vec::new(),
            purchase_contracts: Vec::new(),
            equipment_subsidies: Vec::new(),
            leased_ic: Vec::new(),
        },
    }
}

pub fn event_queue(nc: usize) -> EventQueueState {
    EventQueueState {
        pending_events: Vec::new(),
        player_events: vec![VecDeque::new(); nc],
        script_from: NONE,
        script_from_state: usize::MAX,
        events: Vec::new(),
        script_reward_failures: Vec::new(),
        script_military_hour: None,
        pending_hourly_events: Vec::new(),
        event_sources: Vec::new(),
        event_schedule_sequence: 0,
    }
}

pub fn script_vars(nc: usize, history: &[CountryHistory], st: &Static) -> ScriptVarState {
    ScriptVarState {
        flags: vec![Default::default(); nc],
        global_flags: Default::default(),
        state_flags: vec![Default::default(); st.states.len()],
        flag_info: Default::default(),
        global_arrays: Default::default(),
        country_arrays: vec![Default::default(); nc],
        country_vars: history.iter().map(|h| h.variables.iter().map(|(k, v)| (k.clone(), *v)).collect()).collect(),
        global_vars: Default::default(),
        country_rules: vec![Default::default(); nc],
        event_targets: Vec::new(),
    }
}
