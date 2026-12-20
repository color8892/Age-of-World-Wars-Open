use super::{BattleView, LandAirSuperiorityModifiers, View};
use crate::LandHost;
use crate::land_anti_air::CasAaExposure;
use aoww_data::defines::BombingRules;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::{CountryId, NONE};
use aoww_world::types::{AirMission, AirWingType};
use aoww_world::{FULL, World};
use std::collections::BTreeMap;

pub fn land_air_superiority_modifiers(w: &World, host: &dyn LandHost) -> Vec<LandAirSuperiorityModifiers> {
    let value = |c, key| {
        host.country_intel_modifier(w, c, key).filter(|v| v.is_finite() && v.abs() <= f64::from(f32::MAX)).map(aoww_types::cast::f64_to_f32)
    };
    let read = |c| {
        let owner = CountryId(aoww_types::cast::to_u16(c));
        LandAirSuperiorityModifiers {
            bonus: value(owner, "army_bonus_air_superiority_factor"),
            enemy_bonus: value(owner, "enemy_army_bonus_air_superiority_factor"),
        }
    };
    // An indexed collection preserves country order for the caller, who
    // reports unresolved sources after the join. A live interpreter must
    // observe script effects on the calling thread in the original order.
    let countries = 0..w.st.n_countries;
    if aoww_types::parallel::CAS_COUNTRIES.open(countries.len()) && host.independent_modifier_reads() && rayon::current_num_threads() > 1 {
        use rayon::prelude::*;
        countries.into_par_iter().with_min_len(6).map(read).collect()
    } else {
        countries.map(read).collect()
    }
}

/// Frozen admitted frontage, never a theoretical candidate front.
#[derive(Clone, Debug)]
pub struct CasRequest {
    pub province: u32,
    pub owner: u16,
    pub battle_side: u8,
    pub enemy_width: f32,
    pub target_index: usize,
    pub target_hp: f32,
    pub target_org: f32,
    pub payload_factor: f32,
    /// Engine rule: mean actual AA of this enemy side's candidates, including reserves.
    pub enemy_anti_air: f32,
    /// Actual AA contribution by physical owner, before frontage admission.
    /// Missing identities stay unattributed; no country is inferred from a province.
    pub aa_countries: Vec<(u16, f64)>,
    pub str_factor: f32,
    pub org_factor: f32,
}

#[derive(Clone)]
pub struct CasDamage {
    pub target_index: usize,
    pub str_micro: i32,
    pub org_micro: i32,
    pub owner: u16,
    pub province: u32,
    pub planes: f32,
    pub hp: f64,
    pub strength_fraction: f64,
    pub allocated: Vec<CasAllocation>,
}

#[derive(Clone)]
pub struct CasAllocation {
    pub wing: u32,
    pub planes: f64,
    pub model: Option<u32>,
    pub kind: EquipmentType,
    pub anonymous: f64,
    pub donors: Vec<(u16, f64)>,
}

/// One physical wing/model window is shared only among its reachable real
/// battles. A short-range batch cannot replenish a distant batch's budget.
pub fn cas_window_sources(world: &World, host: &dyn LandHost, front: &[u32], absolute_hour: u32) -> Vec<CasSource> {
    let mut out = Vec::new();
    let mut wings = world
        .air
        .wings
        .iter()
        .filter(|w| {
            w.mission == AirMission::CloseAirSupport
                && host.air_hour_wing_combat_allowed(world, w.id)
                && host.air_cas_attack_allowed(world, w.id)
        })
        .collect::<Vec<_>>();
    wings.sort_by_key(|w| w.id);
    for wing in wings {
        let mut batches = host.aircraft_wing_batches(world, wing);
        batches.sort_by_key(|b| b.0);
        for (model, count) in batches {
            if count == 0 || !host.aircraft_batch_mission_supported(world, wing, model) {
                continue;
            }
            let physical = host.aircraft_batch_sortie_planes(world, wing, count) as f64;
            if physical <= 0.0 {
                continue;
            }
            let planes = physical * host.air_batch_mission_completion(world, wing.id, model);
            let per_plane = host.aircraft_batch_payload(world, wing, model, "air_ground_attack")
                * host.aircraft_sortie_stat_factor(world, wing)
                * count as f64
                / physical;
            let targets = front
                .iter()
                .copied()
                .filter(|&p| {
                    wing.target_zone == world.st.prov_air_zone.get(p as usize).copied()
                        && host.aircraft_batch_reaches(world, wing, model, p as usize)
                })
                .map(|p| {
                    let night = if host.air_operations_is_night(
                        &world.st.map,
                        p as usize,
                        aoww_types::cast::to_u32(host.air_hour_now(world).unwrap_or(world.day as u64 * 24)),
                    ) {
                        host.aircraft_cas_night_effect(world, wing)
                    } else {
                        1.0
                    };
                    (p, (night, per_plane * night))
                })
                .collect();
            let origin =
                host.aircraft_origin_flight(world, wing.id, &[(model, aoww_types::cast::f64_to_u32(physical.min(f64::from(u32::MAX))))]);
            let kind = match wing.wing_type {
                AirWingType::StrategicBomber => EquipmentType::Bomber,
                _ => EquipmentType::Cas,
            };
            out.push(CasSource {
                wing: wing.id,
                model,
                owner: wing.owner,
                planes,
                targets,
                kind,
                window_hour: host.air_hour_now(world).map_or(absolute_hour, |h| aoww_types::cast::to_u32(h.min(u32::MAX as u64))),
                anonymous: origin.0 / physical,
                donors: origin.1.into_iter().map(|(c, n)| (c, n / physical)).collect(),
            });
        }
    }
    out
}

pub struct CasSource {
    pub wing: u32,
    pub model: Option<u32>,
    pub owner: u16,
    pub planes: f64,
    /// Reachable province -> (completed/night plane fraction, attack per allocated plane).
    pub targets: BTreeMap<u32, (f64, f64)>,
    pub kind: EquipmentType,
    pub anonymous: f64,
    pub donors: Vec<(u16, f64)>,
    pub window_hour: u32,
}

pub fn settle_cas_requests(
    sources: &[CasSource],
    requests: &mut Vec<CasRequest>,
    rules: &BombingRules,
    absolute_hour: u32,
) -> Vec<CasDamage> {
    settle_cas_requests_with_aa(sources, requests, rules, absolute_hour).0
}

pub fn settle_cas_requests_with_aa(
    sources: &[CasSource],
    requests: &mut Vec<CasRequest>,
    rules: &BombingRules,
    absolute_hour: u32,
) -> (Vec<CasDamage>, Vec<CasAaExposure>) {
    requests.sort_by_key(|r| (r.owner, r.province, r.battle_side, r.target_index));
    requests.dedup_by_key(|r| (r.owner, r.province, r.battle_side));
    let source_inputs: Vec<aoww_tactics::land_combat::CasSourceInput<'_>> = sources
        .iter()
        .enumerate()
        .map(|(source_index, s)| aoww_tactics::land_combat::CasSourceInput {
            source_index,
            wing: s.wing,
            model: s.model,
            owner: s.owner,
            planes: s.planes,
            targets: &s.targets,
            window_hour: s.window_hour,
        })
        .collect();
    let request_inputs: Vec<aoww_tactics::land_combat::CasRequestInput<'_>> = requests
        .iter()
        .map(|r| aoww_tactics::land_combat::CasRequestInput {
            owner: r.owner,
            province: r.province,
            battle_side: r.battle_side,
            enemy_width: r.enemy_width,
            payload_factor: r.payload_factor,
            enemy_anti_air: r.enemy_anti_air,
            aa_countries: &r.aa_countries,
        })
        .collect();
    let settled = aoww_tactics::land_combat::settle_cas_allocations(
        &source_inputs,
        &request_inputs,
        rules.cas_per_enemy_width,
        absolute_hour,
        NONE,
        |aa| rules.cas_aa_loss_fraction(aa),
    );
    let aa_exposures = settled
        .aa_exposures
        .into_iter()
        .map(|e| CasAaExposure {
            owner: e.owner,
            wing: e.wing,
            model: e.model,
            hour: e.hour,
            defender: e.defender,
            planes: e.planes,
            expected: e.expected,
        })
        .collect();
    let damage = requests
        .iter()
        .enumerate()
        .filter(|(i, _)| settled.payload.get(*i).copied().unwrap_or(0.0) > 0.0)
        .map(|(i, r)| {
            let (hp, org) =
                rules.cas_damage(aoww_types::cast::f64_to_f32(settled.payload.get(i).copied().unwrap_or(0.0).min(f64::from(f32::MAX))));
            let hp = hp * r.str_factor.max(0.0);
            let org = org * r.org_factor.max(0.0);
            let allocated = settled
                .allocations
                .get(i)
                .map(|allocs| {
                    allocs
                        .iter()
                        .filter_map(|a| {
                            let src = sources.get(a.source_index)?;
                            Some(CasAllocation {
                                wing: a.wing,
                                planes: a.planes,
                                kind: src.kind,
                                model: a.model,
                                anonymous: src.anonymous * a.planes,
                                donors: src.donors.iter().map(|&(c, f)| (c, f * a.planes)).collect(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            CasDamage {
                target_index: r.target_index,
                str_micro: aoww_tactics::land_combat::cas_damage_micro(hp, r.target_hp, FULL),
                org_micro: aoww_tactics::land_combat::cas_damage_micro(org, r.target_org, FULL),
                owner: r.owner,
                province: r.province,
                planes: aoww_types::cast::f64_to_f32(settled.planes.get(i).copied().unwrap_or(0.0)),
                hp: f64::from(hp),
                strength_fraction: f64::from(hp / r.target_hp.max(0.01)),
                allocated,
            }
        })
        .collect();
    (damage, aa_exposures)
}

pub fn division_fuel_combat_multiplier(v: &View<'_>, bt: &BattleView<'_>, index: usize) -> f32 {
    let fuel = bt.extras.unit_fuel.get(index).copied().flatten().map(i32::from);
    aoww_tactics::land_combat::division_fuel_combat_multiplier(fuel, v.st.defines.supply_routing.army_out_of_fuel_equipment_mult)
}

#[cfg(test)]
#[path = "cas_cas_budget_tests.rs"]
mod cas_budget_tests;
