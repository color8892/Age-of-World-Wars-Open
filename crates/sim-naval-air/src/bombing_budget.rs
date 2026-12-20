//! v165 user-selected 100 HP building levels and conservative target allocation.
use crate::nuclear::damage_reactor;
use crate::world_view::{StrikeDamageMut, split_strike_damage};
use crate::{Bin, NavalAirHost, state_holder};
use aoww_country::ai::BuildingKind;
use aoww_data::buildings::BuildingDamageFactor;
use aoww_world::World;
pub use aoww_world::state::bombing_budget::BombingDamage;
use aoww_world::{naval_base_level, supply_hub_level};

const LEVEL_HP: u64 = 100_000_000;

/// Receipt in the existing engine's HP units (100 HP per building level).
/// Budget is pre building damage_factor; actual_damage is the quantized,
/// post-factor HP applied, capped by the exact working instances' remaining HP.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BombingOutcome {
    pub budget: f64,
    pub actual_damage: f64,
}

struct Target {
    id: BombingDamage,
    levels: u32,
    weight: f64,
    factor: f64,
}

pub fn bombing_levels(w: &World, host: &dyn NavalAirHost, t: &BombingDamage) -> u32 {
    let s = t.state as usize;
    let p = t.province as usize;
    if s >= w.st.states.len() {
        return 0;
    }
    // A provincial level is owned by this precise state/province key.
    // Do not let malformed save rows alias a live building in another state.
    let provincial = matches!(
        t.kind,
        BuildingKind::LandFort
            | BuildingKind::CoastalFort
            | BuildingKind::Infrastructure
            | BuildingKind::NavalBase
            | BuildingKind::SupplyHub
            | BuildingKind::Railway
    );
    if (provincial && w.st.states.get(s).is_none_or(|st| !st.provinces.contains(&t.province)))
        || (!provincial && t.province != 0)
        || (t.kind == BuildingKind::Railway && (t.province >= t.other || t.other as usize >= w.controller.len()))
        || (t.kind != BuildingKind::Railway && t.other != 0)
    {
        return 0;
    }
    match t.kind {
        BuildingKind::CivilFactory => aoww_types::cast::to_u32(w.buildings.state_civ.get(s).copied().unwrap_or(0).max(0)),
        BuildingKind::MilitaryFactory => aoww_types::cast::to_u32(w.buildings.state_mil.get(s).copied().unwrap_or(0).max(0)),
        BuildingKind::Dockyard => aoww_types::cast::to_u32(w.buildings.state_dock.get(s).copied().unwrap_or(0).max(0)),
        BuildingKind::AirBase => u32::from(w.buildings.state_air_base.get(s).copied().unwrap_or(0)),
        BuildingKind::Refinery => aoww_types::cast::to_u32(w.buildings.state_refinery.get(s).copied().unwrap_or(0).max(0)),
        BuildingKind::AntiAir => u32::from(w.buildings.state_anti_air.get(s).copied().unwrap_or(0)),
        BuildingKind::Radar => u32::from(w.buildings.state_radar.get(s).copied().unwrap_or(0)),
        BuildingKind::EnergyInfrastructure => u32::from(w.buildings.state_energy_infrastructure.get(s).copied().unwrap_or(0)),
        BuildingKind::IndustrialInfrastructure => u32::from(w.buildings.state_industrial_infrastructure.get(s).copied().unwrap_or(0)),
        BuildingKind::RocketSite => crate::missiles::missile_site_level(w, s),
        BuildingKind::LandFort => u32::from(w.buildings.land_forts.get(p).copied().unwrap_or(0)),
        BuildingKind::CoastalFort => u32::from(w.buildings.coastal_forts.get(p).copied().unwrap_or(0)),
        BuildingKind::Infrastructure => aoww_types::cast::to_u32(w.buildings.infra_eff.get(p).copied().unwrap_or(0).max(0)),
        BuildingKind::NavalBase => u32::from(naval_base_level(w, t.province)),
        BuildingKind::SupplyHub => u32::from(supply_hub_level(w, t.province)),
        BuildingKind::Railway => u32::from(host.railway_edge_level(w, t.province, t.other)),
        k if k.reactor_index().is_some() => {
            w.strategic.nuclear_reactors.iter().find(|r| r.state as usize == s && r.building() == k).map_or(0, |r| r.working() as u32)
        }
        _ => 0,
    }
}

fn bombing_target(w: &World, host: &dyn NavalAirHost, id: BombingDamage) -> Option<Target> {
    let levels = bombing_levels(w, host, &id);
    if levels == 0 {
        return None;
    }
    let def = w.st.buildings.defs.get(id.kind.vanilla_id());
    let factor = match def.map(|d| &d.damage_factor) {
        None | Some(BuildingDamageFactor::Unspecified) => 1.0,
        Some(BuildingDamageFactor::Explicit(n)) if *n > 0.0 => *n as f64,
        _ => return None,
    };
    let value = def.map_or(1.0, |d| d.value).max(0.0);
    let r = &w.st.defines.bombing;
    let scale = match id.kind {
        BuildingKind::Infrastructure => r.infra_priority,
        BuildingKind::Railway => r.railway_priority,
        _ => {
            if id.province == 0 {
                r.state_priority * r.state_building_scale
            } else {
                r.province_priority
            }
        }
    };
    let weight = levels as f64 * value * scale;
    (weight.is_finite() && weight > 0.0).then_some(Target { id, levels, weight, factor })
}

fn bombing_targets(w: &World, host: &dyn NavalAirHost, state: usize) -> Vec<Target> {
    let mut ids = Vec::new();
    for kind in [
        BuildingKind::CivilFactory,
        BuildingKind::MilitaryFactory,
        BuildingKind::Dockyard,
        BuildingKind::AirBase,
        BuildingKind::Refinery,
        BuildingKind::AntiAir,
        BuildingKind::Radar,
        BuildingKind::RocketSite,
        BuildingKind::NuclearReactor,
        BuildingKind::HeavyWaterReactor,
        BuildingKind::CommercialReactor,
        BuildingKind::EnergyInfrastructure,
        BuildingKind::IndustrialInfrastructure,
    ] {
        ids.push(BombingDamage { state: aoww_types::cast::to_u32(state), kind, ..Default::default() });
    }
    let holder = state_holder(w, state);
    if let Some(st) = w.st.states.get(state) {
        for &province in &st.provinces {
            if w.controller.get(province as usize) != Some(&aoww_types::CountryId(holder)) {
                continue;
            }
            for kind in [
                BuildingKind::Infrastructure,
                BuildingKind::LandFort,
                BuildingKind::CoastalFort,
                BuildingKind::NavalBase,
                BuildingKind::SupplyHub,
            ] {
                ids.push(BombingDamage { state: aoww_types::cast::to_u32(state), province, kind, ..Default::default() });
            }
            let p = province as usize;
            let start = w.logistics.railway_start.get(p).copied().unwrap_or(0) as usize;
            let end = w.logistics.railway_start.get(p + 1).copied().unwrap_or(0) as usize;
            for i in start..end {
                let Some(&other) = w.logistics.railway_adj.get(i) else {
                    continue;
                };
                if province < other && w.controller.get(other as usize) == Some(&aoww_types::CountryId(holder)) {
                    ids.push(BombingDamage {
                        state: aoww_types::cast::to_u32(state),
                        province,
                        other,
                        kind: BuildingKind::Railway,
                        ..Default::default()
                    });
                }
            }
        }
    }
    ids.sort_by_key(BombingDamage::key);
    ids.dedup_by_key(|t| t.key());
    ids.into_iter().filter_map(|t| bombing_target(w, host, t)).collect()
}

/// Take whole factory or land fort levels that bombing destroyed out of a state or province and carry
/// them as damage. Other kinds are left alone.
pub fn take_bombed_levels_in(damage: &mut StrikeDamageMut, kind: BuildingKind, s: usize, p: usize, levels: u32) {
    match kind {
        BuildingKind::CivilFactory => {
            if let (Some(civ), Some(dmg)) = (damage.buildings.state_civ.get_mut(s), damage.buildings.state_civ_damage.get_mut(s)) {
                *civ -= aoww_types::cast::to_i32(levels);
                *dmg += aoww_types::cast::to_i32(levels);
            }
        }
        BuildingKind::MilitaryFactory => {
            if let (Some(mil), Some(dmg)) = (damage.buildings.state_mil.get_mut(s), damage.buildings.state_mil_damage.get_mut(s)) {
                *mil -= aoww_types::cast::to_i32(levels);
                *dmg += aoww_types::cast::to_i32(levels);
            }
        }
        BuildingKind::LandFort => {
            if let (Some(fort), Some(dmg)) = (damage.buildings.land_forts.get_mut(p), damage.buildings.land_fort_damage.get_mut(p)) {
                *fort -= aoww_types::cast::to_u8(levels);
                *dmg = dmg.saturating_add(aoww_types::cast::to_u8(levels));
            }
        }
        _ => {}
    }
}

fn bombing_whole_levels(w: &mut World, host: &dyn NavalAirHost, t: &BombingDamage, levels: u32) {
    let s = t.state as usize;
    let p = t.province as usize;
    match t.kind {
        BuildingKind::CivilFactory | BuildingKind::MilitaryFactory | BuildingKind::LandFort => {
            take_bombed_levels_in(&mut split_strike_damage(w), t.kind, s, p, levels);
        }
        BuildingKind::Railway => {
            for _ in 0..levels {
                if !host.damage_railway_edge(w, t.province, t.other) {
                    break;
                }
            }
        }
        k if k.reactor_index().is_some() => {
            damage_reactor(w, s, k, levels as f64);
        }
        kind => crate::nuclear_strikes::damage_nuclear_building(w, host, s, t.province, kind, levels),
    }
}

/// Returns allocated pre-damage-factor HP. Filled targets discard overflow;
/// it never hits another instance or newly constructed buildings.
pub fn strategic_bombing_budget(w: &mut World, host: &dyn NavalAirHost, state: usize, payload: f64, window_hours: f64) -> f64 {
    strategic_bombing_outcome(w, host, state, payload, window_hours).budget
}

/// Formal consumers use the applied-damage receipt, not unspent payload.
/// No extra damage or persistent rounding balance is introduced here.
pub fn strategic_bombing_outcome(w: &mut World, host: &dyn NavalAirHost, state: usize, payload: f64, window_hours: f64) -> BombingOutcome {
    reconcile_bombing_damage(w, host);
    let budget = payload * w.st.defines.bombing.damage * (window_hours / 24.0).clamp(0.0, 1.0);
    if !budget.is_finite() || budget <= 0.0 || state >= w.st.states.len() {
        return BombingOutcome::default();
    }
    let targets = bombing_targets(w, host, state);
    let weight = targets.iter().map(|t| t.weight).sum::<f64>();
    if weight <= 0.0 || !weight.is_finite() {
        return BombingOutcome::default();
    }
    let mut applied_micro = 0u64;
    for t in targets {
        let damage = aoww_types::cast::f64_to_u64((budget * t.weight / weight * t.factor * 1_000_000.0).floor());
        let rows = &mut w.air.bombing_runtime.fractions;
        let key = t.id.key();
        let i = match rows.binary_search_by_key(&key, BombingDamage::key) {
            Ok(i) => i,
            Err(i) => {
                rows.insert(i, t.id.clone());
                i
            }
        };
        let Some(row) = rows.get_mut(i) else {
            continue;
        };
        let before = row.hp_micro;
        let total = before.saturating_add(damage).min(t.levels as u64 * LEVEL_HP);
        applied_micro = applied_micro.saturating_add(total.saturating_sub(before));
        let levels = aoww_types::cast::to_u32(total / LEVEL_HP);
        row.hp_micro = total % LEVEL_HP;
        bombing_whole_levels(w, host, &t.id, levels);
    }
    reconcile_bombing_damage(w, host);
    BombingOutcome { budget, actual_damage: applied_micro as f64 / 1_000_000.0 }
}

pub fn reconcile_bombing_damage(w: &mut World, host: &dyn NavalAirHost) {
    let mut rows = std::mem::take(&mut w.air.bombing_runtime.fractions);
    rows.retain(|r| r.hp_micro > 0 && bombing_levels(w, host, r) > 0);
    w.air.bombing_runtime.fractions = rows;
}

/// Logistics spill damages the actual hub province's infrastructure. It
/// shares the same 100 HP level and fractional ledger as strategic bombing.
pub fn logistics_infrastructure_damage(w: &mut World, host: &dyn NavalAirHost, state: usize, province: u32, hp: f64) {
    if !hp.is_finite() || hp <= 0.0 || !w.st.states.get(state).is_some_and(|s| s.provinces.contains(&province)) {
        return;
    }
    let id = BombingDamage { state: aoww_types::cast::to_u32(state), province, kind: BuildingKind::Infrastructure, ..Default::default() };
    let Some(t) = bombing_target(w, host, id) else {
        return;
    };
    let damage = aoww_types::cast::f64_to_u64((hp * t.factor * 1_000_000.0).floor());
    let rows = &mut w.air.bombing_runtime.fractions;
    let key = t.id.key();
    let i = match rows.binary_search_by_key(&key, BombingDamage::key) {
        Ok(i) => i,
        Err(i) => {
            rows.insert(i, t.id.clone());
            i
        }
    };
    let Some(row) = rows.get_mut(i) else {
        return;
    };
    let total = row.hp_micro.saturating_add(damage).min(t.levels as u64 * LEVEL_HP);
    let levels = aoww_types::cast::to_u32(total / LEVEL_HP);
    row.hp_micro = total % LEVEL_HP;
    bombing_whole_levels(w, host, &t.id, levels);
    reconcile_bombing_damage(w, host);
}

pub fn state_bombing_runtime(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.item(&mut w.air.bombing_runtime);
    let rows = &w.air.bombing_runtime.fractions;
    if b.is_err() {
        return;
    }
    if !rows.windows(2).all(|r| matches!(r, [a, b] if a.key() < b.key()))
        || rows.iter().any(|r| {
            r.hp_micro == 0
                || r.hp_micro >= LEVEL_HP
                || r.state as usize >= w.st.states.len()
                || bombing_levels(w, host, r) == 0
                || (r.province != 0 && !w.st.states.get(r.state as usize).is_some_and(|st| st.provinces.contains(&r.province)))
                || (r.kind == BuildingKind::Railway && (r.province >= r.other || r.other as usize >= w.controller.len()))
                || (r.kind != BuildingKind::Railway && r.other != 0)
                || (matches!(
                    r.kind,
                    BuildingKind::CivilFactory
                        | BuildingKind::MilitaryFactory
                        | BuildingKind::Dockyard
                        | BuildingKind::AirBase
                        | BuildingKind::Refinery
                        | BuildingKind::AntiAir
                        | BuildingKind::Radar
                        | BuildingKind::RocketSite
                        | BuildingKind::NuclearReactor
                        | BuildingKind::HeavyWaterReactor
                        | BuildingKind::CommercialReactor
                        | BuildingKind::EnergyInfrastructure
                        | BuildingKind::IndustrialInfrastructure
                ) && r.province != 0)
        })
    {
        b.fail("invalid fractional strategic building HP");
    }
}
