//! Engine rules: native cipher reward tree, independent direct-intel receipts,
//! and explicit physical coordinated air attacks. No token/combat-pool grants.
use crate::{CoordinatedStrikePrep, IntelCommandError, IntelHost};
use aoww_intel::data::OperationDef;
pub use aoww_intel::effects::{CipherCompletion, CovertAttack, CovertStrike, DirectIntelReward, IntelEffects};
use aoww_intel::effects::{ReceiptBounds, completion_key, key, receipts_valid, reward_key, strike_key};
use aoww_save::Bin;
use aoww_script::Script;
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::World;
pub use aoww_world::types::CovertSourcePhase;
use aoww_world::types::{AirMission, RunningOperation};
fn mission(code: u8) -> AirMission {
    if code == 0 { AirMission::PortStrike } else { AirMission::NavalStrike }
}
/// Walk only the supported cipher grammar. Native weighted entries remain in
/// source order, including repeated weights. Unknown effects fail closed.
pub fn cipher_extra(def: &OperationDef, day: u32, owner: CountryId, target: u16) -> Option<(f32, [f64; 4])> {
    fn walk(tree: &Script, day: u32, owner: CountryId, target: u16, path: &mut u32, out: &mut (f32, [f64; 4])) -> Option<()> {
        for item in &tree.items {
            let name = item.key.as_deref()?;
            match name {
                "ROOT" => walk(item.value.as_block()?, day, owner, target, path, out)?,
                "random_list" => {
                    let rows = item.value.as_block()?;
                    let weights = rows
                        .items
                        .iter()
                        .map(|i| i.key.as_deref()?.parse::<f64>().ok().filter(|w| w.is_finite() && *w > 0.0))
                        .collect::<Option<Vec<_>>>()?;
                    let total = weights.iter().sum::<f64>();
                    if !total.is_finite() || total <= 0.0 {
                        return None;
                    }
                    *path = path.wrapping_add(1);
                    let keys = [1, u64::from(day), u64::from(*path), u64::from(target), u64::from(owner.raw())];
                    let mut roll = rng::unit(Stream::IntelOperations, &keys) * total;
                    let mut selected = rows.items.len() - 1;
                    for (i, w) in weights.iter().enumerate() {
                        roll -= w;
                        if roll < 0.0 {
                            selected = i;
                            break;
                        }
                    }
                    walk(rows.items.get(selected)?.value.as_block()?, day, owner, target, path, out)?;
                }
                "add_decryption" => {
                    let b = item.value.as_block()?;
                    if b.get_str("target") != Some("FROM") {
                        return None;
                    }
                    if b.items.iter().any(|i| !matches!(i.key.as_deref(), Some("target" | "ratio"))) {
                        return None;
                    }
                    let value = b.get("ratio")?.as_f64()?;
                    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                        return None;
                    }
                    out.0 += aoww_types::cast::f64_to_f32(value);
                }
                "add_intel" => {
                    let b = item.value.as_block()?;
                    if b.get_str("target") != Some("FROM") {
                        return None;
                    }
                    for i in &b.items {
                        let index = match i.key.as_deref()? {
                            "target" => continue,
                            "civilian_intel" => 0,
                            "army_intel" => 1,
                            "navy_intel" => 2,
                            "airforce_intel" => 3,
                            _ => return None,
                        };
                        let amount = i.value.as_f64()?;
                        if !amount.is_finite() || !(0.0..=100.0).contains(&amount) {
                            return None;
                        }
                        *out.1.get_mut(index)? += amount;
                    }
                }
                _ => return None,
            }
        }
        Some(())
    }
    let mut out = (0.0, [0.0; 4]);
    walk(def.extra_outcome.as_ref()?, day, owner, target, &mut 0, &mut out)?;
    (out.0 <= 1.0 && out.1.iter().all(|v| *v <= 100.0)).then_some(out)
}
pub fn direct_intel_rewards(w: &World, owner: CountryId) -> Vec<serde_json::Value> {
    w.intel
        .effects
        .rewards
        .iter()
        .filter(|r| r.owner == owner)
        .map(|r| {
            serde_json::json!({
        "source":"operation_capture_cipher","target":r.target,"completion":r.completion,"granted_day":r.granted_day,
        "expires_day":r.expires_day,"active":w.day<r.expires_day,"levels":r.levels})
        })
        .collect()
}
pub fn can_prepare_coordinated_strike(
    host: &dyn IntelHost,
    w: &World,
    owner: CountryId,
    operation: usize,
    target: u16,
    slots: &[u8],
    region: u16,
    wing: u32,
    order: AirMission,
) -> Result<(), IntelCommandError> {
    let def = w.st.intel_data.operations.get(operation).ok_or(IntelCommandError::invalid("unknown operation"))?;
    if def.id != "operation_coordinated_strike" || def.covert_attacks == 0 {
        return Err(IntelCommandError::forbidden("operation has no native coordinated attacks"));
    }
    host.checked_operation_preparation(w, owner, operation, target, slots)?;
    if w.intel
        .effects
        .strikes
        .iter()
        .any(|r| r.owner == owner && r.operation == aoww_types::cast::to_u16(operation) && r.target == target && r.completion == u32::MAX)
    {
        return Err(IntelCommandError::invalid("coordinated strike receipt sequence exhausted"));
    }
    if w.intel.effects.strikes.iter().any(|r| r.wing == wing && !r.finished) {
        return Err(IntelCommandError::conflict("wing already assigned to coordinated strike"));
    }
    covert_source_error(host, w, owner, target, region, wing, order, CovertSourcePhase::Prepare).map_err(IntelCommandError::refusal)
}
pub fn coordinated_strike_choices(w: &World, owner: CountryId) -> Vec<serde_json::Value> {
    let mut wings = w
        .air
        .wings
        .iter()
        .filter(|w| w.owner == owner && matches!(w.mission, AirMission::PortStrike | AirMission::NavalStrike))
        .collect::<Vec<_>>();
    wings.sort_by_key(|w| w.id);
    wings.into_iter().filter_map(|w|Some(serde_json::json!({"wing":w.id,"strategic_region":w.target_zone?,"mission":if w.mission==AirMission::PortStrike{"port_strike"}else{"naval_strike"},"count":w.count}))).collect()
}
pub fn coordinated_strike_results(w: &World, owner: CountryId) -> Vec<serde_json::Value> {
    w.intel.effects.strikes.iter().filter(|r|r.owner==owner).map(|r|serde_json::json!({"target":r.target,"operation":r.operation,
        "completion":r.completion,"strategic_region":r.strategic_region,"wing":r.wing,"mission":if r.mission==0{"port_strike"}else{"naval_strike"},
        "launched":r.launched,"finished":r.finished,"failure":r.failure,"remaining":r.remaining,"next_hour":r.next_hour,"attacks":r.attacks})).collect()
}

pub fn intel_effect_completion(w: &World, owner: CountryId, operation: u16, target: u16) -> u32 {
    w.intel.preparation.completions.iter().find(|r| r.owner == owner && r.def == operation && r.target == target).map_or(0, |r| r.count)
}

pub fn grant_cipher_intel(w: &mut World, owner: CountryId, op: &RunningOperation, completion: u32, levels: [f64; 4]) {
    let Some(def) = w.st.intel_data.operations.get(op.def as usize).filter(|d| d.id == "operation_capture_cipher") else {
        return;
    };
    if owner == op.target
        || w.alive.get(owner.index()) != Some(&true)
        || w.alive.get(op.target as usize) != Some(&true)
        || levels.iter().any(|v| !v.is_finite() || !(0.0..=100.0).contains(v))
    {
        return;
    }
    let k = key(owner.raw(), op.def, op.target, completion);
    let Err(receipt) = w.intel.effects.cipher_completions.binary_search_by_key(&k, completion_key) else {
        return;
    };
    w.intel
        .effects
        .cipher_completions
        .insert(receipt, CipherCompletion { owner: owner.raw(), operation: op.def, target: op.target, completion });
    // No direct reward is displayed for an ordinary/67 outcome. Completion
    // dedup is independent from positive grant sources and survives expiry.
    if !levels.iter().any(|v| *v > 0.0) {
        return;
    }
    let Err(i) = w.intel.effects.rewards.binary_search_by_key(&k, reward_key) else {
        return;
    };
    // Engine lifetime = native operation duration; stacking adds independent
    // live receipts before existing country factor/cap. Expired receipts stay
    // as dedup tombstones and never become tokens or reusable intel pools.
    w.intel.effects.rewards.insert(
        i,
        DirectIntelReward {
            owner: owner.raw(),
            target: op.target,
            operation: op.def,
            completion,
            granted_day: w.day,
            expires_day: w.day.saturating_add(def.days.max(1)),
            levels,
        },
    );
}

pub fn operation_reward_intel(w: &World, owner: CountryId, target: u16) -> [f64; 4] {
    let mut levels = [0.0; 4];
    for row in &w.intel.effects.rewards {
        if row.owner == owner && row.target == target && row.granted_day <= w.day && w.day < row.expires_day {
            for (v, gain) in levels.iter_mut().zip(row.levels) {
                *v += gain;
            }
        }
    }
    levels
}

pub fn covert_source_error(
    host: &dyn IntelHost,
    world: &World,
    owner: CountryId,
    target: u16,
    region: u16,
    wing: u32,
    order: AirMission,
    phase: CovertSourcePhase,
) -> Result<(), String> {
    if !matches!(order, AirMission::PortStrike | AirMission::NavalStrike) {
        return Err("select port strike or naval strike".into());
    }
    if region as usize >= world.st.num_air_zones {
        return Err("unknown strategic region".into());
    }
    if owner == target || world.alive.get(owner.index()) != Some(&true) || world.alive.get(target as usize) != Some(&true) {
        return Err("inactive covert strike countries".into());
    }
    host.covert_strike_wing_error(world, owner, target, region, wing, order, phase)
}

/// Four 6h covert flights request one additional daily physical fuel budget.
/// Pending operations stage this stock through the ordinary airport route,
/// flow cap and once-per-day refill; no direct national-to-flight shortcut.
pub fn covert_daily_fuel_request(w: &World, wing: u32, normal: u64) -> u64 {
    w.intel
        .effects
        .strikes
        .iter()
        .filter(|r| r.wing == wing && !r.finished)
        .map(|r| if r.launched { normal.saturating_mul(r.remaining.min(4) as u64).div_ceil(4) } else { normal })
        .fold(0, u64::saturating_add)
}

pub fn accept_coordinated_selection(
    w: &mut World,
    owner: CountryId,
    operation: u16,
    target: u16,
    strategic_region: u16,
    wing: u32,
    order: AirMission,
) {
    let completion = w
        .intel
        .effects
        .strikes
        .iter()
        .filter(|r| r.owner == owner && r.operation == operation && r.target == target)
        .map(|r| r.completion)
        .max()
        .map_or(0, |n| n.saturating_add(1));
    let k = key(owner.raw(), operation, target, completion);
    let Err(i) = w.intel.effects.strikes.binary_search_by_key(&k, strike_key) else {
        return;
    };
    w.intel.effects.strikes.insert(
        i,
        CovertStrike {
            owner: owner.raw(),
            target,
            operation,
            completion,
            strategic_region,
            wing,
            mission: u8::from(order == AirMission::NavalStrike),
            prepared_day: w.day,
            ..Default::default()
        },
    );
}

pub fn cancel_coordinated_selection(w: &mut World, owner: CountryId, operation: u16, target: u16) {
    for row in &mut w.intel.effects.strikes {
        if row.owner == owner && row.operation == operation && row.target == target && !row.launched && !row.finished {
            row.finished = true;
            row.failure = "operation cancelled or detected".into();
        }
    }
}

pub fn launch_coordinated_strike(host: &dyn IntelHost, w: &mut World, owner: CountryId, op: &RunningOperation) {
    let Some(i) = w
        .intel
        .effects
        .strikes
        .iter()
        .position(|r| r.owner == owner && r.operation == op.def && r.target == op.target && !r.launched && !r.finished)
    else {
        return;
    };
    let Some(row) = w.intel.effects.strikes.get(i).cloned() else {
        return;
    };
    let failure = if !w.wars.at_war(owner.raw(), op.target) {
        Some("declaration of war refused".into())
    } else {
        covert_source_error(host, w, owner, op.target, row.strategic_region, row.wing, mission(row.mission), CovertSourcePhase::Launch)
            .err()
    };
    let count = w.st.intel_data.operations.get(op.def as usize).map_or(0, |d| d.covert_attacks);
    let hour = (w.day as u64 + 1).saturating_mul(24);
    let Some(row) = w.intel.effects.strikes.get_mut(i) else {
        return;
    };
    if let Some(reason) = failure {
        row.finished = true;
        row.failure = reason;
        return;
    }
    row.launched = true;
    row.remaining = count;
    row.next_hour = hour;
}

pub fn reconcile_coordinated_selections(w: &mut World) {
    for row in &mut w.intel.effects.strikes {
        if !row.launched
            && !row.finished
            && !w
                .people
                .agency
                .get(row.owner as usize)
                .and_then(Option::as_ref)
                .is_some_and(|a| a.operations.iter().any(|op| op.def == row.operation && op.target == row.target))
        {
            row.finished = true;
            row.failure = "preparing operation or assigned operative removed".into();
        }
    }
}

pub fn coordinated_strikes_hour(host: &dyn IntelHost, world: &mut World, hour: u64) {
    reconcile_coordinated_selections(world);
    let due = world
        .intel
        .effects
        .strikes
        .iter()
        .enumerate()
        .filter(|(_, r)| r.launched && !r.finished && r.remaining > 0 && r.next_hour <= hour)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    for i in due {
        let Some(row) = world.intel.effects.strikes.get(i).cloned() else {
            continue;
        };
        let order = mission(row.mission);
        let result = if !world.wars.at_war(row.owner, row.target) {
            Err("covert strike war ended".into())
        } else {
            covert_source_error(
                host,
                world,
                CountryId(row.owner),
                row.target,
                row.strategic_region,
                row.wing,
                order,
                CovertSourcePhase::Flight,
            )
        };
        if let Err(reason) = result {
            if let Some(r) = world.intel.effects.strikes.get_mut(i) {
                r.finished = true;
                r.failure = reason;
            }
            continue;
        }
        let Some(&w) = world.air.wings.iter().find(|w| w.id == row.wing && w.owner == row.owner) else {
            continue;
        };
        let (sorties, fuel) = host.covert_strike_sorties_and_fuel(world, &w);
        let Some(fuel_per_day) = fuel else {
            if let Some(r) = world.intel.effects.strikes.get_mut(i) {
                r.finished = true;
                r.failure = "covert mission fuel rate unavailable".into();
            }
            continue;
        };
        let required = aoww_types::cast::f64_to_u64((fuel_per_day * 1_000_000.0 / 4.0).ceil());
        let paid = host.consume_air_fuel_micro(world, &w, required);
        // Admission checked the real buffer immediately before this debit.
        if paid != required {
            if let Some(r) = world.intel.effects.strikes.get_mut(i) {
                r.finished = true;
                r.failure = "covert fuel payment incomplete".into();
            }
            continue;
        }
        // Durable receipt precedes the true serial mission consumer. Replaying
        // an hour cannot debit/resolve this window again. No synthetic losses.
        let hp_before = world.naval.runtime.ships().filter(|ship| ship.owner == row.target).map(|ship| ship.hp as f64).sum::<f64>();
        if let Some(r) = world.intel.effects.strikes.get_mut(i) {
            r.attacks.push(CovertAttack { hour, fuel_micro: paid, sorties, hull_damage: 0.0 });
            r.remaining -= 1;
            r.next_hour = hour.saturating_add(6);
            r.finished = r.remaining == 0;
        }
        let previous_filter = world.air.hour_runtime.strike_filter.replace([row.wing].into_iter().collect());
        let previous_target = world.air.hour_runtime.covert_target.replace(row.target);
        let previous_hour = world.air.hour_runtime.hour.replace(hour);
        host.covert_air_strike(
            world,
            order == AirMission::PortStrike,
            row.strategic_region,
            CountryId(row.owner),
            aoww_types::cast::to_i32(sorties.min(i32::MAX as u32)),
        );
        let hp_after = world.naval.runtime.ships().filter(|ship| ship.owner == row.target).map(|ship| ship.hp as f64).sum::<f64>();
        if let Some(last) = world.intel.effects.strikes.get_mut(i).and_then(|r| r.attacks.last_mut()) {
            last.hull_damage = (hp_before - hp_after).max(0.0);
        }
        world.air.hour_runtime.strike_filter = previous_filter;
        world.air.hour_runtime.covert_target = previous_target;
        world.air.hour_runtime.hour = previous_hour;
    }
}

/// Deterministic AI path uses only existing mission orders and real sources;
/// the same public preflight must accept it before World::apply can mutate.
pub fn ai_coordinated_strike_command(host: &dyn IntelHost, world: &World, owner: CountryId) -> Option<CoordinatedStrikePrep> {
    let (operation, op_def) = world.st.intel_data.operations.iter().enumerate().find(|(_, d)| d.id == "operation_coordinated_strike")?;
    let needed = op_def.operatives as usize;
    let a = world.people.agency.get(owner.index())?.as_ref()?;
    let slots = a.operatives.iter().filter(|o| o.ready && o.captured.is_none()).map(|o| o.slot).take(needed).collect::<Vec<_>>();
    let mut wings = world
        .air
        .wings
        .iter()
        .filter(|w| w.owner == owner && matches!(w.mission, AirMission::PortStrike | AirMission::NavalStrike))
        .collect::<Vec<_>>();
    wings.sort_by_key(|w| w.id);
    for target in 0..aoww_types::cast::to_u16(world.st.n_countries) {
        for w in &wings {
            let Some(region) = w.target_zone else {
                continue;
            };
            if can_prepare_coordinated_strike(host, world, owner, operation, target, &slots, region, w.id, w.mission).is_ok() {
                return Some(CoordinatedStrikePrep {
                    owner,
                    operation,
                    target,
                    operatives: slots,
                    strategic_region: region,
                    wing: w.id,
                    mission: w.mission,
                });
            }
        }
    }
    None
}

pub fn clear_intel_operation_effects_country(w: &mut World, country: CountryId) {
    w.intel.effects.cipher_completions.retain(|r| r.owner != country && r.target != country);
    w.intel.effects.rewards.retain(|r| r.owner != country && r.target != country);
    w.intel.effects.strikes.retain(|r| r.owner != country && r.target != country);
}

pub fn state_intel_operation_effects(w: &mut World, b: &mut Bin) {
    let mut completions = if b.writing() { w.intel.effects.cipher_completions.clone() } else { Vec::new() };
    let mut rewards = if b.writing() { w.intel.effects.rewards.clone() } else { Vec::new() };
    let mut strikes = if b.writing() { w.intel.effects.strikes.clone() } else { Vec::new() };
    b.vec(&mut completions);
    b.vec(&mut rewards);
    b.vec(&mut strikes);
    if b.is_err() {
        return;
    }
    let bounds = ReceiptBounds {
        countries: w.st.n_countries,
        day: w.day,
        air_zones: w.st.num_air_zones,
        next_wing_id: w.air.air_service.next_wing_id,
    };
    let operations = &w.st.intel_data.operations;
    let invalid = !receipts_valid(
        &completions,
        &rewards,
        &strikes,
        bounds,
        |op| operations.get(op as usize).is_some_and(|d| d.id == "operation_capture_cipher"),
        |op| operations.get(op as usize).filter(|d| d.id == "operation_coordinated_strike").map(|d| d.covert_attacks as usize),
    );
    if invalid {
        b.fail("invalid direct intelligence or physical coordinated-strike receipts");
        return;
    }
    if !b.writing() {
        w.intel.effects = IntelEffects { cipher_completions: completions, rewards, strikes };
    }
}
