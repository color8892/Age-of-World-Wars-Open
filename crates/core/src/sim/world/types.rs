use super::{Duration, FRONTAGE};

pub use aoww_world::types::{
    Agency, AirMission, AirWing, AirWingType, Army, ArmyGroup, ArmyPlan, Battle, BattlePlan, Division, DivisionKind, FULL, Fleet,
    GlobalFlag, LeaderProgress, NO_HOP, NO_SLOT, NavalForce, NavalMission, Operative, PlanKind, ProductionLine, Reserves, ResourceSabotage,
    RunningOperation, State, TacticalDirective, Training, UNREACHED, VoyagePhase, WarMode, build_state_neighbors, category_slots,
    decision_state, diplo, leader_extra, plane_kind, res, resistance_after_daily_change, take_planes,
};

/// CPU time spent inside AI route planning, summed over threads (profiling).
pub(super) static AI_BUSY_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn take_ai_busy() -> Duration {
    Duration::from_nanos(AI_BUSY_NS.swap(0, std::sync::atomic::Ordering::Relaxed))
}
pub use aoww_sim_economy::factory_capacity::EQUIPMENT_PER_FACTORY_DAY;

pub use aoww_sim_economy::recruitment::MANPOWER_PER_DIVISION;
pub use aoww_world::{
    DISRUPTION_SCALE, HOURS_PER_DAY, HUB_MOTORIZATION_LEVELS, RAIL_LAND, RAIL_NAVAL, RAIL_NONE, RAILWAY_SPILL_SCALE, REINFORCE_PER_DAY,
    supply_disruption_throughput_factor,
};
/// Speed of divisions moving by rail, as a multiple of marching (4 km/h).
pub(super) const RAIL_SPEEDUP: i32 = 6;

pub use aoww_sim_economy::hub_trucks::hub_motorization_truck_cost;

#[cfg(any(test, feature = "test-support"))]
pub(super) use aoww_sim_naval_air::air_navy::air_ops::logistics_train_disruption_factor;

/// Flow-field range in hops. Must span the largest country: with a shorter range
/// the far side of a big country never learns about a distant front and its
/// divisions stay idle while a small neighbour walks in.
pub(super) const AI_MAX_DEPTH: u16 = 1000;
/// Flow-field bonus (in hops) for front provinces facing enemy divisions.
pub(super) const THREAT_PULL: u32 = 30;
/// Further flow-field bonus for threatened fronts on the country's own 1936 land.
pub(super) const CORE_PULL: u32 = 20;
/// Divisions counted towards the crowding penalty. High enough that armies
/// spread along the front instead of piling into one province.
pub(super) const CROWD_CAP: u32 = 300;
/// A division within this many hops of its theatre's border fights there by
/// the flow field; farther away it marches to that border first.
pub(super) const THEATRE_REACH: u16 = 4 * MARCH_COST;
/// Theatre distance of one marching step (a rail step is 1).
pub(super) const MARCH_COST: u16 = 6;
const _: () = assert!(MARCH_COST as i32 == RAIL_SPEEDUP);

/// Flow-field penalty (in hops) for a front province already holding `n`
/// divisions: 3 each up to the combat width, 25 for each beyond it, as those
/// cannot fight there. Without the steep part a huge army piled onto a short,
/// near front (the Soviet Union on Estonia's border) while a distant one
/// (Central Asia) was lost for lack of troops.
pub(super) fn crowd_penalty(n: u32) -> u32 {
    let width = aoww_types::cast::to_u32(FRONTAGE / i64::from(FULL));
    let n = n.min(CROWD_CAP);
    3 * n.min(width) + 25 * n.saturating_sub(width)
}

/// The template a division was built from, if its owner still has it.
pub use aoww_world::template_of;
