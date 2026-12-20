//! Scripted equipment rewards, per-grant provenance and variant-creation snapshots.
use super::{Bin, CountryId, EquipmentType, LicenseImportSnapshot, Static, World, equipment_designs};
use crate::EconomyHost;
use crate::equipment_conversion::refresh_equipment_conversion_rewards;
pub use aoww_economy::equipment_rewards::{EquipmentReward, EquipmentRewardSnapshot};
use aoww_economy::mio::{MioEquipmentBonus, MioProduction};
use std::collections::{BTreeMap, HashSet};

fn apply_mio_equipment_bonus(bonus: &MioEquipmentBonus, mut stats: aoww_data::equipment::Stats) -> aoww_data::equipment::Stats {
    let scale = |v: &mut f32, f: f32| *v *= (1.0 + f).max(0.0);
    scale(&mut stats.soft_attack, bonus.soft_attack);
    scale(&mut stats.hard_attack, bonus.hard_attack);
    scale(&mut stats.air_attack, bonus.air_attack);
    scale(&mut stats.defense, bonus.defense);
    scale(&mut stats.breakthrough, bonus.breakthrough);
    scale(&mut stats.ap_attack, bonus.ap_attack);
    scale(&mut stats.armor, bonus.armor);
    scale(&mut stats.hardness, bonus.hardness);
    stats.hardness = stats.hardness.min(1.0);
    stats
}

pub fn equipment_reward_matches(st: &Static, selector: &str, equipment: &str, categories: &[String]) -> bool {
    if let Some(alias) = st.aircraft_catalog.as_ref().as_ref().and_then(|catalog| catalog.duplicate_archetypes.get(selector))
        && alias.archetype.as_deref() == st.equipment.archetype_of(equipment)
        && !alias.types.is_empty()
        && alias.types.iter().any(|kind| categories.contains(kind))
    {
        return true;
    }
    selector == equipment
        || st.equipment.archetype_of(equipment) == Some(selector)
        || st.naval_catalog.archetype_of(equipment) == Some(selector)
        || st.equipment.equipment_types(equipment).contains(selector)
        || categories.iter().any(|category| category == selector)
}

pub fn equipment_reward_snapshot_valid(rewards: &[EquipmentReward], snapshot: &EquipmentRewardSnapshot) -> bool {
    snapshot.grants.iter().all(|(&id, bonus)| {
        id > 0
            && usize::try_from(id - 1).ok().and_then(|idx| rewards.get(idx)).is_some_and(|reward| reward.id == id && reward.bonus == *bonus)
    }) && snapshot.combined(&BTreeMap::new()).values().all(|value| value.is_finite())
}

pub fn equipment_model_stat(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    design: &equipment_designs::EquipmentDesign,
    key: &str,
) -> Option<f64> {
    design.plan.stats.get(key).map(|value| {
        *value
            * (1.0
                + design.mio_equipment_bonus.get(key).copied().unwrap_or(0.0)
                + effective_equipment_rewards(w, host, owner, design).bonus(key))
            .max(0.0)
    })
}

pub fn equipment_reward_snapshot(
    w: &World,
    _host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    categories: &[String],
    inherited: Option<&EquipmentRewardSnapshot>,
    instant_only: bool,
) -> EquipmentRewardSnapshot {
    let mut out = inherited.cloned().unwrap_or_default();
    for reward in &w.countries.equipment_rewards {
        if !reward.retired
            && reward.country == owner
            && (!instant_only || reward.instant)
            && equipment_reward_matches(&w.st, &reward.selector, equipment, categories)
        {
            out.grants.entry(reward.id).or_insert_with(|| reward.bonus.clone());
        }
    }
    out
}

pub fn effective_equipment_rewards(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    design: &equipment_designs::EquipmentDesign,
) -> EquipmentRewardSnapshot {
    let categories = aoww_world::shared_reads::aircraft_design_profile(&w.air.air_service.aircraft_design_profiles, design.id)
        .map(|p| p.types.to_vec())
        .unwrap_or_default();
    equipment_reward_snapshot(w, host, owner, &design.plan.equipment, &categories, Some(&design.equipment_rewards), true)
}

pub fn equipment_batch_reliability(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    design: &equipment_designs::EquipmentDesign,
    delta_ppm: i32,
) -> f64 {
    (design.plan.stats.get("reliability").copied().unwrap_or(0.0)
        * (1.0
            + design.mio_equipment_bonus.get("reliability").copied().unwrap_or(0.0)
            + effective_equipment_rewards(w, host, owner, design).bonus("reliability"))
        .max(0.0)
        + delta_ppm as f64 / 1_000_000.0)
        .max(0.0)
}

pub fn production_batch_reliability_delta(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    kind: EquipmentType,
    model: u32,
    maker: Option<u32>,
    production: MioProduction,
) -> i32 {
    let delta = if let Some(design) = crate::equipment_inventory::equipment_design_any(w, model) {
        equipment_batch_reliability(w, host, owner, design, 0) * production.reliability as f64
    } else {
        let enabled = crate::licenses::enabled_equipment(w, owner.index());
        let equipment = w.st.equipment.best_enabled_model(kind.archetype(), &enabled);
        let raw = w.st.equipment.best_enabled_reliability(kind.archetype(), &enabled) as f64;
        // Reuse the design's equipment layer for the actual maker; no
        // national historical share can modify an existing physical batch.
        let mut prototype = equipment_designs::EquipmentDesign::default();
        prototype.plan.stats.insert("reliability".into(), raw);
        prototype.mio_equipment_bonus = maker.map(|m| crate::mio::mio_design_equipment_bonus(w, m, equipment, kind)).unwrap_or_default();
        let equipment_value = prototype.equipment_stat("reliability").unwrap_or(raw);
        equipment_value * (1.0_f64 + production.reliability as f64).max(0.0) - raw
    };
    aoww_types::cast::f64_to_i32((delta * 1_000_000.0).round().clamp(-1_000_000.0, f64::from(i32::MAX)))
}

pub fn equipment_model_combat(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    design: &equipment_designs::EquipmentDesign,
) -> aoww_data::equipment::Stats {
    let mut copy = design.clone();
    copy.equipment_rewards = effective_equipment_rewards(w, host, owner, design);
    copy.combat_stats()
}

pub fn anonymous_equipment_combat(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    archetype: &str,
    enabled: &HashSet<&str>,
    mio: Option<&MioEquipmentBonus>,
) -> aoww_data::equipment::Stats {
    let model = w.st.equipment.best_enabled_model(archetype, enabled);
    let reward = equipment_reward_snapshot(w, host, owner, model, &[], None, true);
    let mut bonus = mio.copied().unwrap_or_default();
    for (key, value) in [
        ("soft_attack", &mut bonus.soft_attack),
        ("air_attack", &mut bonus.air_attack),
        ("hard_attack", &mut bonus.hard_attack),
        ("defense", &mut bonus.defense),
        ("breakthrough", &mut bonus.breakthrough),
        ("ap_attack", &mut bonus.ap_attack),
        ("armor_value", &mut bonus.armor),
        ("hardness", &mut bonus.hardness),
    ] {
        *value += aoww_types::cast::f64_to_f32(reward.bonus(key));
    }
    apply_mio_equipment_bonus(&bonus, w.st.equipment.best_enabled(archetype, enabled))
}

pub fn grant_equipment_rewards(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    mut rewards: Vec<EquipmentReward>,
) -> Result<(), String> {
    let mut staged = w.clone();
    grant_equipment_rewards_inner(&mut staged, host, owner, &mut rewards)?;
    *w = staged;
    Ok(())
}

pub fn state_equipment_rewards(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.countries.equipment_rewards);
    if b.is_err() {
        return;
    }
    for (i, reward) in world.countries.equipment_rewards.iter().enumerate() {
        if reward.id != i as u64 + 1
            || reward.country as usize >= world.st.n_countries
            || reward.selector.is_empty()
            || reward.bonus.is_empty()
            || reward.bonus.iter().any(|(key, value)| key.is_empty() || !value.is_finite())
            || reward.project.is_some_and(|p| p as usize >= world.st.special_projects.projects.len())
        {
            b.fail("invalid equipment reward ledger");
            return;
        }
    }
    let rewards = &world.countries.equipment_rewards;
    let valid = world.equipment.equipment_designs.iter().flatten().all(|d| equipment_reward_snapshot_valid(rewards, &d.equipment_rewards))
        && world.naval.designs.iter().flatten().all(|d| equipment_reward_snapshot_valid(rewards, &d.snapshot.rewards))
        && world.naval.historical_designs.iter().flatten().all(|d| equipment_reward_snapshot_valid(rewards, &d.snapshot.rewards))
        && world.naval.equipment_snapshots.values().all(|s| equipment_reward_snapshot_valid(rewards, &s.rewards))
        && world.naval.work.iter().all(|w| equipment_reward_snapshot_valid(rewards, &w.equipment_rewards));
    if !valid {
        b.fail("invalid equipment reward provenance");
    }
    for license in &world.commerce.equipment_market.production_licensing.imports {
        let snapshot = match &license.snapshot {
            LicenseImportSnapshot::Equipment { design, .. } => &design.equipment_rewards,
            LicenseImportSnapshot::Naval { design } => &design.snapshot.rewards,
        };
        if !equipment_reward_snapshot_valid(rewards, snapshot) {
            b.fail("invalid licensed equipment reward provenance");
            return;
        }
    }
}

fn grant_equipment_rewards_inner(
    world: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    rewards: &mut Vec<EquipmentReward>,
) -> Result<(), String> {
    if world.alive.get(owner.index()) != Some(&true) || rewards.is_empty() {
        return Err("invalid equipment reward country or empty bonus".into());
    }
    let first = (world.countries.equipment_rewards.len() as u64).checked_add(1).ok_or("equipment reward id overflow")?;
    for (i, reward) in rewards.iter_mut().enumerate() {
        reward.id = first.checked_add(i as u64).ok_or("equipment reward id overflow")?;
        reward.country = owner.raw();
        reward.retired = false;
        if reward.selector.is_empty()
            || reward.bonus.is_empty()
            || reward.bonus.iter().any(|(key, value)| key.is_empty() || !value.is_finite())
            || reward.project.is_some_and(|p| p as usize >= world.st.special_projects.projects.len())
        {
            return Err("invalid equipment reward".into());
        }
    }
    // Validate the sum before publishing any grant or changing existing equipment.
    let mut sums = BTreeMap::<String, f64>::new();
    for reward in world.countries.equipment_rewards.iter().filter(|r| !r.retired && r.country == owner.raw()).chain(rewards.iter()) {
        for (key, value) in &reward.bonus {
            *sums.entry(key.clone()).or_default() += value;
        }
    }
    if sums.values().any(|v| !v.is_finite()) {
        return Err("equipment reward sum overflow".into());
    }
    let has_instant = rewards.iter().any(|reward| reward.instant);
    let old_len = world.countries.equipment_rewards.len();
    world.countries.equipment_rewards.append(rewards);
    if has_instant && let Err(error) = host.apply_instant_naval_equipment_rewards(world, owner) {
        world.countries.equipment_rewards.truncate(old_len);
        return Err(error);
    }
    let updates: Vec<_> = world
        .equipment
        .equipment_designs
        .get(owner.index())
        .map(|ds| ds.iter().filter(|d| !d.retired).map(|d| (d.id, effective_equipment_rewards(world, host, owner, d))).collect())
        .unwrap_or_default();
    if let Some(ds) = world.equipment.equipment_designs.get_mut(owner.index()) {
        for (id, snapshot) in updates {
            if let Some(design) = ds.iter_mut().find(|d| d.id == id) {
                design.equipment_rewards = snapshot;
            }
        }
    }
    refresh_equipment_conversion_rewards(world, host, owner)?;
    host.refresh_template_combat_of(world, owner.raw());
    Ok(())
}
