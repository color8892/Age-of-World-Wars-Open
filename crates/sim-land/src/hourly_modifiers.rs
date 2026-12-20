//! Resolve division modifiers for the next hourly land batch.
use crate::{LandHost, army_hq};
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use std::collections::HashMap;

/// Per-division `cas_damage_reduction` (sorted by division id); `None` marks an unknown modifier source.
pub fn land_cas_damage_reduction(w: &mut World, host: &dyn LandHost, hq: &army_hq::DeployedHqIndex) -> Vec<(u32, Option<f64>)> {
    project_cas_damage_reduction(w, host, hq).settle(w, host)
}

/// Immutable batch result. Diagnostics are applied by the caller after
/// the preceding country modifiers, in owner order even on worker runs.
#[derive(Default)]
pub struct CasDamageSnapshot {
    rows: Vec<(u32, Option<f64>)>,
    unknown_owners: Vec<bool>,
}

impl CasDamageSnapshot {
    pub fn settle(self, w: &mut World, host: &dyn LandHost) -> Vec<(u32, Option<f64>)> {
        for (owner, unknown) in self.unknown_owners.into_iter().enumerate() {
            if unknown {
                host.note_reward_failure(w, CountryId(aoww_types::cast::to_u16(owner)), "cas_damage_reduction");
            }
        }
        self.rows
    }
}

pub fn project_cas_damage_reduction(w: &World, host: &dyn LandHost, hq: &army_hq::DeployedHqIndex) -> CasDamageSnapshot {
    if w.divisions.is_empty() {
        return CasDamageSnapshot::default();
    }
    let country_base = division_owner_modifiers(w, host, "cas_damage_reduction");
    let mut trait_cache = HashMap::<(u32, u16), Option<f64>>::new();
    let mut trait_scratch = Vec::<&str>::new();
    let mut commander_cas_trait = |commander: u32, owner: u16| -> Option<f64> {
        if let Some(&cached) = trait_cache.get(&(commander, owner)) {
            return cached;
        }
        let result = if aoww_world::inspection::captured_army_leader(w, commander).is_some()
            || host.character_country(w, commander).raw() != owner
        {
            Some(0.0)
        } else if let Some(ch) = w.people.character_data.characters.get(commander as usize) {
            trait_scratch.clear();
            for name in
                ch.leader.as_ref().into_iter().flat_map(|r| r.traits.iter()).chain(w.people.traits_added.get(&ch.id).into_iter().flatten())
            {
                if host.unit_leader_has_trait(w, commander, name) {
                    trait_scratch.push(name.as_str());
                }
            }
            trait_scratch.sort_unstable();
            trait_scratch.dedup();
            let amount: f64 = trait_scratch
                .iter()
                .filter_map(|&name| w.st.border_war_traits.traits.get(name))
                .filter_map(|t| t.modifiers.get("cas_damage_reduction"))
                .sum();
            amount.is_finite().then_some(amount)
        } else {
            None
        };
        trait_cache.insert((commander, owner), result);
        result
    };
    let mut marshal_by_army: Vec<(u16, u32, u32)> = Vec::new();
    for group in &w.army_command.army_groups {
        if let Some(marshal) = group.marshal {
            for &army_id in &group.armies {
                marshal_by_army.push((group.owner, army_id, marshal));
            }
        }
    }
    marshal_by_army.sort_unstable();
    let mut div_army_bonus: Vec<(u32, u16, u32, Option<f64>)> = Vec::new();
    let marshal_ratio = w.st.defines.field_marshal_army_bonus_ratio as f64;
    for army in &w.army_command.armies {
        if army.divisions.is_empty() {
            continue;
        }
        let general_bonus = match army.general {
            Some(g) => commander_cas_trait(g, army.owner),
            None => Some(0.0),
        };
        let marshal_bonus = match marshal_by_army.binary_search_by_key(&(army.owner, army.id), |r| (r.0, r.1)) {
            Ok(idx) => marshal_by_army.get(idx).and_then(|r| commander_cas_trait(r.2, army.owner)).map(|v| v * marshal_ratio),
            Err(_) => Some(0.0),
        };
        let combined = match (general_bonus, marshal_bonus) {
            (Some(g), Some(m)) => Some(g + m),
            _ => None,
        };
        for &div_id in &army.divisions {
            div_army_bonus.push((div_id, army.owner, army.id, combined));
        }
    }
    div_army_bonus.sort_unstable_by_key(|r| (r.0, r.1, r.2));
    let has_hq = !w.army_command.army_hq_deployments.is_empty();
    let mut unknown_owners = vec![false; w.st.n_countries];
    let mut rows = Vec::with_capacity(w.divisions.len());
    for division in &w.divisions {
        let reduction = country_base.get(division.owner.index()).copied().flatten().and_then(|mut value| {
            if division.army != NONE {
                let start = div_army_bonus.partition_point(|r| r.0 < division.id);
                for r in div_army_bonus.get(start..).unwrap_or_default() {
                    if r.0 != division.id {
                        break;
                    }
                    if r.1 == division.owner && r.2 == division.army as u32 {
                        value += r.3?;
                        break;
                    }
                }
            }
            if has_hq {
                value += hq.get(division).map_or(0.0f32, |s| s.cas_damage_reduction) as f64;
            }
            value.is_finite().then_some(value)
        });
        if reduction.is_none()
            && w.alive.get(division.owner.index()) == Some(&true)
            && let Some(flag) = unknown_owners.get_mut(division.owner.index())
        {
            *flag = true;
        }
        rows.push((division.id, reduction));
    }
    rows.sort_unstable_by_key(|row| row.0);
    CasDamageSnapshot { rows, unknown_owners }
}

// Only commanders and army membership are stable across batches. A grant,
// decision or script can change a country's rate while its roster is unchanged.
fn division_owner_modifiers(w: &World, host: &dyn LandHost, key: &str) -> Vec<Option<f64>> {
    use rayon::prelude::*;
    let mut mask = vec![false; w.st.n_countries];
    for d in &w.divisions {
        if let Some(slot) = mask.get_mut(d.owner.index()) {
            *slot = true;
        }
    }
    let read = |(c, owns): (usize, bool)| {
        if owns { host.country_intel_modifier(w, CountryId(aoww_types::cast::to_u16(c)), key) } else { None }
    };
    if aoww_types::parallel::LAND_INTEL_COUNTRIES.open(mask.len()) && host.independent_modifier_reads() && rayon::current_num_threads() > 1
    {
        mask.into_par_iter().enumerate().with_min_len(8).map(read).collect()
    } else {
        mask.into_iter().enumerate().map(read).collect()
    }
}

pub fn land_reinforce_static_parts(w: &World, host: &dyn LandHost) -> LandReinforceStatic {
    if w.army_command.armies.is_empty() && w.army_command.army_hq_deployments.is_empty() {
        return LandReinforceStatic { army_entries: Vec::new(), div_army_index: Vec::new() };
    }
    let has_thunder_dlc = w.st.installed_dlcs.contains("Thunder at Our Gates");
    let default_scaling = if has_thunder_dlc {
        let rules = &w.st.defines.army_hq;
        aoww_types::cast::f64_to_f32(rules.communications(&rules.leader_mod, None, rules.no_hq_leader_mod))
    } else {
        1.0
    };
    let marshal_ratio = w.st.defines.field_marshal_army_bonus_ratio as f64;
    let mut commander_cache: HashMap<(u32, u16, bool), Vec<f32>> = HashMap::new();
    let mut trait_scratch = Vec::<&str>::new();
    let mut commander_vals = |ch: u32, owner: u16, marshal: bool| -> Vec<f32> {
        if let Some(cached) = commander_cache.get(&(ch, owner, marshal)) {
            return cached.clone();
        }
        let mut vals = Vec::new();
        if let Some(character) = w.people.character_data.characters.get(ch as usize)
            && aoww_world::inspection::army_leader_available(w, CountryId(owner), ch)
            && (!marshal || character.leader.as_ref().is_some_and(|l| l.is_field_marshal()))
        {
            trait_scratch.clear();
            for name in character
                .leader
                .as_ref()
                .into_iter()
                .flat_map(|l| l.traits.iter())
                .chain(w.people.traits_added.get(&character.id).into_iter().flatten())
            {
                if host.unit_leader_has_trait(w, ch, name) {
                    trait_scratch.push(name.as_str());
                }
            }
            trait_scratch.sort_unstable();
            trait_scratch.dedup();
            for &name in &trait_scratch {
                if let Some(def) = w.st.border_war_traits.traits.get(name) {
                    let value = if marshal {
                        def.shared_modifiers.get("land_reinforce_rate").copied().unwrap_or(0.0) * marshal_ratio
                            + def.marshal_modifiers.get("land_reinforce_rate").copied().unwrap_or(0.0)
                    } else {
                        def.modifiers.get("land_reinforce_rate").copied().unwrap_or(0.0)
                    };
                    vals.push(aoww_types::cast::f64_to_f32(value));
                }
            }
        }
        commander_cache.insert((ch, owner, marshal), vals.clone());
        vals
    };
    let mut army_entries: Vec<(Vec<f32>, f32)> = Vec::with_capacity(w.army_command.armies.len());
    let mut div_army_index: Vec<(u32, u16, u32, usize)> = Vec::new();
    for army in &w.army_command.armies {
        if army.divisions.is_empty() {
            continue;
        }
        let mut vals = match army.general {
            Some(ch) => commander_vals(ch, army.owner, false),
            None => Vec::new(),
        };
        if let Some(ch) = w
            .army_command
            .army_groups
            .iter()
            .find(|group| group.owner == army.owner && group.armies.contains(&army.id))
            .and_then(|group| group.marshal)
            && Some(ch) != army.general
        {
            vals.extend(commander_vals(ch, army.owner, true));
        }
        let mut default_bonus = 0.0f32;
        for &v in &vals {
            default_bonus += v * default_scaling;
        }
        let idx = army_entries.len();
        army_entries.push((vals, default_bonus));
        for &div_id in &army.divisions {
            div_army_index.push((div_id, army.owner, army.id, idx));
        }
    }
    div_army_index.sort_unstable_by_key(|r| (r.0, r.1, r.2));
    LandReinforceStatic { army_entries, div_army_index }
}

/// Snapshot rows stay in division order until the batch is committed.
pub fn land_reinforce_rate_table_from_static(
    w: &World,
    host: &dyn LandHost,
    static_parts: &LandReinforceStatic,
    hq: &army_hq::DeployedHqIndex,
    distances: &HashMap<u32, u32>,
) -> Vec<(u32, Option<f32>)> {
    let national = division_owner_modifiers(w, host, "land_reinforce_rate");
    if w.army_command.armies.is_empty() && w.army_command.army_hq_deployments.is_empty() {
        w.divisions
            .iter()
            .map(|d| {
                let value = national
                    .get(d.owner.index())
                    .copied()
                    .flatten()
                    .filter(|sum| sum.is_finite() && sum.abs() <= f32::MAX as f64)
                    .map(aoww_types::cast::f64_to_f32);
                (d.id, value)
            })
            .collect()
    } else {
        let has_hq = !w.army_command.army_hq_deployments.is_empty();
        let has_distances = !distances.is_empty();
        let army_entries = &static_parts.army_entries;
        let div_army_index = &static_parts.div_army_index;
        let rate = |d: &aoww_world::types::Division| {
            let value = national.get(d.owner.index()).copied().flatten().and_then(|country| {
                let mut local = 0.0f32;
                if d.army != NONE {
                    let start = div_army_index.partition_point(|r| r.0 < d.id);
                    for r in div_army_index.get(start..).unwrap_or_default() {
                        if r.0 != d.id {
                            break;
                        }
                        if r.1 == d.owner && r.2 == d.army as u32 {
                            if let Some((vals, default_bonus)) = army_entries.get(r.3) {
                                if has_distances && let Some(&dist) = distances.get(&d.id) {
                                    let rules = &w.st.defines.army_hq;
                                    let factor = aoww_types::cast::f64_to_f32(rules.communications(
                                        &rules.leader_mod,
                                        Some(dist),
                                        rules.no_hq_leader_mod,
                                    ));
                                    for &v in vals {
                                        local += v * factor;
                                    }
                                } else {
                                    local += default_bonus;
                                }
                            }
                            break;
                        }
                    }
                }
                if has_hq && let Some(stats) = hq.get(d) {
                    for &term in &stats.land_reinforce_terms {
                        local += term;
                    }
                }
                let sum = country + local as f64;
                (sum.is_finite() && sum.abs() <= f32::MAX as f64).then_some(aoww_types::cast::f64_to_f32(sum))
            });
            (d.id, value)
        };
        if aoww_types::parallel::LAND_REINFORCE_DIVISIONS.open(w.divisions.len()) && rayon::current_num_threads() > 1 {
            use rayon::prelude::*;
            w.divisions.par_iter().with_min_len(512).map(rate).collect()
        } else {
            w.divisions.iter().map(rate).collect()
        }
    }
}

pub struct LandReinforceStatic {
    army_entries: Vec<(Vec<f32>, f32)>,
    div_army_index: Vec<(u32, u16, u32, usize)>,
}
