//! The AI puts its reserve aircraft into wings (docs/ai.md#air-wings).

use crate::ai_naval::player_managed;
use crate::{AI_RULES_NAVAL, AiHost, AiJointOrder};
use aoww_ai_api::is_exercise_army;
use aoww_types::CountryId;
use aoww_types::NONE;
use aoww_world::World;
use aoww_world::types::{AirMission, AirWingType};
use aoww_world::{FULL, NO_HOP};

/// Planes one air base level holds (`air_operations` crowding).
const PLANES_PER_BASE_LEVEL: u64 = 200;

/// A country whose reserve holds a full wing of a kind forms one, at its air base with the most
/// free room. At most one wing per kind a day. Transports, for countries with the paratrooper
/// technology, go to the airborne and air supply planners; scouts to no planner yet.
pub fn ai_form_air_wings(w: &mut World, host: &dyn AiHost) {
    let size = aoww_types::cast::to_u32(w.st.defines.wing_size.max(1)).min(w.st.defines.air_wing_max_size);
    let reserves = aoww_world::shared_reads::reserves(w);
    for (c, reserve) in reserves.iter().enumerate() {
        if w.alive.get(c) != Some(&true)
            || player_managed(w, c)
            || w.st.ai_legacy.get(c).copied().unwrap_or(0) & AI_RULES_NAVAL != 0
            || w.people.exile.hosts.get(c).copied().flatten().is_some()
            || short_of_fuel(w, c)
        {
            continue;
        }
        let owner = CountryId(aoww_types::cast::to_u16(c));
        let transports = if aoww_world::helpers::paratroopers_researched(w, c) { reserve.transports } else { 0 };
        for (kind, available) in [
            (AirWingType::Fighter, reserve.fighters),
            (AirWingType::CAS, reserve.cas),
            (AirWingType::StrategicBomber, reserve.bombers),
            (AirWingType::Transport, transports),
        ] {
            // A wing of transports is as many as one airborne operation and its losses want.
            let count = if kind == AirWingType::Transport { size.min(transport_wing_size(w)) } else { size };
            if i64::from(available) < i64::from(count) {
                continue;
            }
            let Some(base) = roomiest_base(w, host, owner, u64::from(count)) else { break };
            // Applied one at a time: the next kind sees the room this wing took.
            host.apply_joint_orders(w, &[AiJointOrder::DeployAirWing { owner, base_state: base, wing_type: kind, count }]);
        }
    }
}

/// Transports one airborne operation and its losses want: one and a half times the planes a
/// paradrop needs at least. The production plan builds the same number.
pub fn transport_wing_size(w: &World) -> u32 {
    aoww_types::cast::to_u32(w.st.defines.paradrop_min_planes.max(1)).saturating_mul(3) / 2
}

/// In peace the wings train until they reach the training cap and the divisions exercise until
/// theirs; both then stand by. At war the planners get them back. Training burns fuel and wears
/// aircraft and equipment, so it uses only a surplus: it starts with the fuel store at three
/// quarters of the base capacity and stops below three fifths. Countries under player control
/// keep their own orders; a government in exile or a naval-rules country only gets stopped.
pub fn ai_peace_training(w: &mut World, host: &dyn AiHost) {
    let air_cap = f64::from(w.st.defines.air_wing_training_max);
    let xp_max = f64::from(w.st.defines.air_wing_xp_max);
    let exp_cap = aoww_types::cast::f32_to_u16(
        w.st.defines.unit_exp_levels.get(w.st.defines.training_max_level as usize).map_or(10_000.0, |t| t * 10_000.0 - 1.0),
    );
    let min_strength = aoww_types::cast::f32_to_i32((w.st.defines.training_min_strength * FULL as f32).ceil());
    let exercise_army: Vec<Option<u32>> = {
        let mut ids = vec![None; w.st.n_countries];
        for a in w.army_command.armies.iter().filter(|a| is_exercise_army(a)) {
            if let Some(slot) = ids.get_mut(usize::from(a.owner)) {
                *slot = Some(a.id);
            }
        }
        ids
    };
    let mut exercisable = vec![Vec::new(); w.st.n_countries];
    let mut capped = vec![Vec::new(); w.st.n_countries];
    for d in &w.divisions {
        let c = d.owner.index();
        let Some(slot) = exercisable.get_mut(c) else { continue };
        if d.army != NONE {
            if d.exp >= exp_cap
                && exercise_army.get(c).copied().flatten() == Some(u32::from(d.army))
                && let Some(list) = capped.get_mut(c)
            {
                list.push(d.id);
            }
        } else if !d.manual
            && d.exp < exp_cap
            && d.strength >= min_strength
            && d.front == NONE
            && d.order == NO_HOP
            && d.next == NO_HOP
            && w.controller.get(d.loc as usize).copied() == Some(d.owner)
        {
            slot.push(d.id);
        }
    }
    for c in 0..w.st.n_countries {
        if w.alive.get(c) != Some(&true) || player_managed(w, c) {
            continue;
        }
        let owner = CountryId(aoww_types::cast::to_u16(c));
        let may_train = w.st.ai_legacy.get(c).copied().unwrap_or(0) & AI_RULES_NAVAL == 0
            && w.people.exile.hosts.get(c).copied().flatten().is_none()
            && !w.wars.any(owner.raw());
        // Hysteresis: a country already training goes on until the store falls below 3/5.
        let army = exercise_army.get(c).copied().flatten();
        let can_start = may_train && !fuel_below(w, c, 3, 4);
        let can_go_on = may_train && !fuel_below(w, c, 3, 5);
        let mut orders = Vec::new();
        if army.is_some() && !can_go_on {
            orders.push(AiJointOrder::StopExercise { owner });
        } else if army.is_some() || can_start {
            let release = capped.get_mut(c).map(std::mem::take).unwrap_or_default();
            if army.is_some() && !release.is_empty() {
                orders.push(AiJointOrder::ReleaseDivisions { owner, divisions: release });
            }
            let join = exercisable.get_mut(c).map(std::mem::take).unwrap_or_default();
            if !join.is_empty() {
                orders.push(AiJointOrder::ExerciseDivisions { owner, divisions: join });
            }
        }
        for wing in w
            .air
            .wings
            .iter()
            .filter(|a| a.owner == owner.raw() && a.count > 0 && !matches!(a.wing_type, AirWingType::Transport | AirWingType::Scout))
        {
            if w.naval.carrier_air_wings.iter().any(|r| r.wing == wing.id && r.ship.is_some())
                || host.raid_wing_busy(w, wing.id)
                || host.carrier_recovery_busy(w, wing.id)
            {
                continue;
            }
            let units = w
                .air
                .wing_experience
                .binary_search_by_key(&wing.id, |x| x.wing)
                .ok()
                .and_then(|i| w.air.wing_experience.get(i))
                .map_or(0, |x| x.xp);
            let trained = f64::from(units) / 10_000.0 * xp_max >= air_cap;
            let training = wing.mission == AirMission::Training;
            let want = if trained || !(if training { can_go_on } else { can_start }) {
                if !training && !may_train {
                    continue;
                }
                AirMission::None
            } else {
                AirMission::Training
            };
            if wing.mission != want && (training || may_train) {
                orders.push(AiJointOrder::SetAirMission { owner, wing_id: wing.id, mission: want, target_zone: None });
            }
        }
        if !orders.is_empty() {
            host.apply_joint_orders(w, &orders);
        }
    }
}

/// New wings burn fuel the army and navy need: none is formed while the store is below half of
/// the country's base capacity.
fn short_of_fuel(w: &World, c: usize) -> bool {
    fuel_below(w, c, 1, 2)
}

/// The store holds less than `num/den` of the country's base capacity.
fn fuel_below(w: &World, c: usize, num: i64, den: i64) -> bool {
    let fuel = w.pools.fuel.get(c).copied().unwrap_or(0);
    fuel.saturating_mul(den) < w.pools.max_fuel.get(c).copied().unwrap_or(0).saturating_mul(num)
}

/// The air base `owner` holds with the most room for `planes` more, the lowest state first.
fn roomiest_base(w: &World, host: &dyn AiHost, owner: CountryId, planes: u64) -> Option<u16> {
    let mut stationed = vec![0u64; w.buildings.state_air_base.len()];
    for wing in &w.air.wings {
        if w.naval.carrier_air_wings.iter().any(|r| r.wing == wing.id && r.ship.is_some()) {
            continue;
        }
        if let Some(total) = stationed.get_mut(usize::from(wing.base_state)) {
            *total += u64::from(wing.count);
        }
    }
    w.buildings
        .state_air_base
        .iter()
        .zip(&stationed)
        .enumerate()
        .filter_map(|(base, (&level, &used))| {
            let free = (u64::from(level) * PLANES_PER_BASE_LEVEL).checked_sub(used)?;
            (free >= planes && host.is_air_base_of(w, base, owner)).then_some((free, std::cmp::Reverse(base)))
        })
        .max()
        .map(|(_, std::cmp::Reverse(base))| aoww_types::cast::to_u16(base))
}

/// Divisions short of supply by at least this many per mille are worth an airlift.
const AIR_SUPPLY_MIN_LACK: u16 = 500;

/// What a division short of fuel counts as: wholly unsupplied (a tank without fuel is as stuck as a
/// division without supply), so a zone of such divisions outranks one of half-supplied infantry.
const AIR_FUEL_LACK: u16 = 1000;

/// A division whose fuel buffer holds less than this percent of its capacity is as worth an airlift
/// as one short of supply (engine rule, docs/ai.md#air-fuel-lift).
const AIR_FUEL_LOW_PERCENT: u64 = 30;

/// A country at war sends its idle transport wings to the air zones where its divisions are
/// short of supply, the worst zone first, one zone a wing, and takes them back to stand by when
/// no zone needs them. Wings an airborne operation holds, wings on other work and the wings of
/// a country with an operation under way stay out: an operation needs them on standby.
pub fn ai_air_supply(w: &mut World, host: &dyn AiHost) {
    if !w.air.wings.iter().any(|a| a.wing_type == AirWingType::Transport && a.count > 0) {
        return;
    }
    let mut lack: std::collections::BTreeMap<(u16, u16), u32> = std::collections::BTreeMap::new();
    let low_fuel: std::collections::BTreeSet<(u16, u32)> = w
        .logistics
        .unit_fuel_buffers
        .iter()
        .filter(|r| {
            r.branch == 0
                && r.capacity_micro > 0
                && r.stored_micro.saturating_mul(100) < r.capacity_micro.saturating_mul(AIR_FUEL_LOW_PERCENT)
        })
        .map(|r| (r.owner, r.id))
        .collect();
    for d in &w.divisions {
        // Short of supply, or of fuel (counted as the same shortage): either is worth the flight.
        let short = if low_fuel.contains(&(d.owner.raw(), d.id)) { AIR_FUEL_LACK } else { d.supply_lack };
        if d.strength > 0
            && short >= AIR_SUPPLY_MIN_LACK
            && let Some(&zone) = w.st.prov_air_zone.get(d.loc as usize)
        {
            *lack.entry((d.owner.raw(), zone)).or_default() += u32::from(short);
        }
    }
    let mut orders = Vec::new();
    for c in 0..w.st.n_countries {
        let owner = CountryId(aoww_types::cast::to_u16(c));
        if w.alive.get(c) != Some(&true)
            || player_managed(w, c)
            || !w.wars.any(owner.raw())
            || w.army_command.ai_airborne_operations.contains_key(&owner.raw())
        {
            continue;
        }
        let mut zones: Vec<(u32, u16)> = lack.range((owner.raw(), 0)..=(owner.raw(), u16::MAX)).map(|(&(_, zone), &n)| (n, zone)).collect();
        zones.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for wing in w.air.wings.iter().filter(|a| a.owner == owner.raw() && a.wing_type == AirWingType::Transport && a.count > 0) {
            if !matches!(wing.mission, AirMission::None | AirMission::AirSupply)
                || host.airborne_transport_wing_reserved(w, wing.id)
                || host.raid_wing_busy(w, wing.id)
            {
                continue;
            }
            // The worst zone this wing's base reaches; one wing a zone.
            let reachable =
                zones.iter().position(|&(_, zone)| host.air_mission_order_allowed(w, owner, wing.id, AirMission::AirSupply, Some(zone)));
            match reachable.map(|i| zones.remove(i).1) {
                Some(zone) if wing.mission != AirMission::AirSupply || wing.target_zone != Some(zone) => {
                    orders.push(AiJointOrder::SetAirMission {
                        owner,
                        wing_id: wing.id,
                        mission: AirMission::AirSupply,
                        target_zone: Some(zone),
                    });
                }
                None if wing.mission == AirMission::AirSupply => {
                    orders.push(AiJointOrder::SetAirMission { owner, wing_id: wing.id, mission: AirMission::None, target_zone: None });
                }
                _ => {}
            }
        }
    }
    if !orders.is_empty() {
        host.apply_joint_orders(w, &orders);
    }
}
