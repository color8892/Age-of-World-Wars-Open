use super::production_with_energy;
use crate::EconomyHost;
use crate::equipment_combat::named_division_combat;
use crate::equipment_designs::{freeze_produced_train_model, production_line_technology_ready};
use crate::equipment_inventory::{draw_equipment_named_in, equipment_design_any_of};
use crate::lend_lease::plane_index;
use crate::lend_lease_aircraft::{draw_cargo_aircraft, receive_cargo_aircraft};
use aoww_data::characters::{SKILL_MAX_PLANNING_PER_MILLE, SKILL_PLANNING_SPEED_PER_CENT};
use aoww_data::modifiers::CountryMods;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::types::TacticalDirective;
use aoww_world::{EquipmentState, NO_HOP, NONE, World, state_holder, state_of_province};
use rayon::iter::IntoParallelRefMutIterator;
use rayon::iter::ParallelIterator;
use std::collections::{BTreeSet, HashMap, HashSet};

pub(super) fn is_missile_kind(kind: EquipmentType) -> bool {
    matches!(
        kind,
        EquipmentType::GuidedMissile | EquipmentType::BallisticMissile | EquipmentType::NuclearMissile | EquipmentType::SamMissile
    )
}

fn debug_assert_stock_rows(equipment: &EquipmentState, s: usize, t: usize) {
    debug_assert!(
        [s, t].iter().all(|&c| c < equipment.stockpiles.len() && c < equipment.named_inventory.stock.len()),
        "equipment stock rows must cover every country (source {s}, target {t})"
    );
}

/// The fuel `country` gains in a day: `base` scaled by its `fuel_gain_factor` (never negative).
pub fn scaled_fuel_gain(w: &World, country: usize, base: i64) -> i64 {
    let m = w.countries.country_mods.get(country).copied().unwrap_or_default();
    aoww_economy::production::scaled_fuel_gain(base, m.fuel_gain_factor_from_states, m.fuel_gain_from_states, m.fuel_gain)
}

/// The fuel stockpile `country` can hold.
pub fn fuel_capacity(w: &World, country: usize) -> i64 {
    let base = w.pools.max_fuel.get(country).copied().unwrap_or(0);
    let m = w.countries.country_mods.get(country).copied().unwrap_or_default();
    aoww_economy::production::fuel_capacity(base, m.max_fuel_add, m.max_fuel_building, m.max_fuel_factor)
}

pub fn production(w: &mut World, host: &dyn EconomyHost) {
    if let Err(e) = try_production(w, host) {
        host.diag(&format!("production requires resolved live energy inputs: {e}"));
    }
}

/// Unknown state inputs reject before even the origin-ledger reconciliation writes.
pub fn try_production(w: &mut World, host: &dyn EconomyHost) -> Result<(), String> {
    produce(w, host, false)
}

pub(super) fn produce(w: &mut World, host: &dyn EconomyHost, market_settled: bool) -> Result<(), String> {
    let energy = crate::energy::energy_reports_checked(w, host).map(|r| r.into_iter().map(|r| r.class_coverage).collect::<Vec<_>>())?;
    if !host.train_inventory_valid(w) {
        return Err("production requires valid physical train inventory".into());
    }
    let nc = w.production.production_lines.len();
    let catalog_lengths: Vec<_> = w.equipment.equipment_designs.iter().map(Vec::len).collect();
    let next_design_id = w.equipment.next_design_id;
    let prepared = (|| -> Result<Vec<Vec<Option<u32>>>, String> {
        let mut train_models = vec![Vec::new(); nc];
        for c in 0..nc {
            let len = w.production.production_lines.get(c).map_or(0, Vec::len);
            let alive = w.alive.get(c).copied().unwrap_or(false);
            if !alive {
                if let Some(row) = train_models.get_mut(c) {
                    row.resize(len, None);
                }
                continue;
            }
            if let Some(row) = train_models.get_mut(c) {
                row.reserve(len);
            }
            for idx in 0..len {
                let line = w.production.production_lines.get(c).and_then(|rows| rows.get(idx)).copied();
                let is_train = line.is_some_and(|l| l.equipment_type == EquipmentType::Train && l.factories > 0 && l.remaining != Some(0));
                let id = if is_train && let Some(line) = line {
                    if production_line_technology_ready(w, host, CountryId(aoww_types::cast::to_u16(c)), &line) {
                        freeze_produced_train_model(w, host, CountryId(aoww_types::cast::to_u16(c)), &line).map_err(|e| e.to_string())?
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(row) = train_models.get_mut(c) {
                    row.push(id);
                }
            }
        }
        Ok(train_models)
    })();
    let train_models = match prepared {
        Ok(models) => models,
        Err(error) => {
            for (row, len) in w.equipment.equipment_designs.iter_mut().zip(catalog_lengths) {
                row.truncate(len);
            }
            w.equipment.next_design_id = next_design_id;
            return Err(error);
        }
    };
    if !market_settled {
        super::advance_efficiency(w, host);
        w.commerce.trade.res_production = crate::trade::resource_production(w, host);
    }
    production_with_energy(w, host, &energy, &train_models);
    Ok(())
}

/// Exact land models can be selected only from the tracked design lots.
pub fn send_named_model_stock(w: &mut World, source: u16, target: u16, model: &str, amount: i64) -> Result<(), &'static str> {
    let (mut econ, read) = crate::world_view::split(w);
    send_named_model_stock_in(&mut econ, &read, source, target, model, amount)
}

pub fn send_named_model_stock_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    source: u16,
    target: u16,
    model: &str,
    mut amount: i64,
) -> Result<(), &'static str> {
    let (s, t) = (source as usize, target as usize);
    if s >= read.st.n_countries || t >= read.st.n_countries || amount < 0 {
        return Err("invalid model transfer");
    }
    debug_assert_stock_rows(econ.equipment, s, t);
    let Some(stock_s) = econ.equipment.named_inventory.stock.get(s) else {
        return Err("invalid model transfer");
    };
    let models: Vec<_> = stock_s
        .0
        .keys()
        .filter_map(|id| {
            let design = equipment_design_any_of(econ.equipment, *id)?;
            (design.plan.equipment == model).then_some((*id, design.kind?.stock_slot()?))
        })
        .collect();
    if models.is_empty() {
        return Err("exact model stock unavailable; anonymous category stock cannot be selected");
    }
    if s == t {
        return Ok(());
    }
    for (id, slot) in models {
        let available = econ.equipment.named_inventory.stock.get(s).and_then(|st| st.0.get(&id).copied()).unwrap_or(0);
        let stock_s_slot = econ.equipment.stockpiles.get(s).and_then(|r| r.get(slot).copied()).unwrap_or(0);
        let stock_t_slot = econ.equipment.stockpiles.get(t).and_then(|r| r.get(slot).copied()).unwrap_or(0);
        let n = amount.min(available).min(stock_s_slot).min(i64::MAX - stock_t_slot);
        if n <= 0 {
            continue;
        }
        let subset = econ.equipment.named_inventory.stock.get_mut(s).map(|st| st.take_model_subset(id, n, available)).unwrap_or_default();
        if let Some(slot_s) = econ.equipment.stockpiles.get_mut(s).and_then(|r| r.get_mut(slot)) {
            *slot_s -= n;
        }
        if let Some(slot_t) = econ.equipment.stockpiles.get_mut(t).and_then(|r| r.get_mut(slot)) {
            *slot_t += n;
        }
        if let Some(stock_s_map) = econ.equipment.named_inventory.stock.get_mut(s)
            && let Some(value) = stock_s_map.0.get_mut(&id)
        {
            *value -= n;
            if *value == 0 {
                stock_s_map.0.remove(&id);
            }
        }
        if let Some(stock_t_map) = econ.equipment.named_inventory.stock.get_mut(t) {
            stock_t_map.merge(subset);
        }
        amount -= n;
        if amount == 0 {
            break;
        }
    }
    Ok(())
}

/// Transfer existing land category stock, retaining tracked model identities.
pub fn send_stock_equipment(w: &mut World, source: u16, target: u16, kind: EquipmentType, amount: i64) -> Result<(), &'static str> {
    let (mut econ, read) = crate::world_view::split(w);
    send_stock_equipment_in(&mut econ, &read, source, target, kind, amount)
}

pub fn send_stock_equipment_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    source: u16,
    target: u16,
    kind: EquipmentType,
    amount: i64,
) -> Result<(), &'static str> {
    let (s, t) = (source as usize, target as usize);
    if s >= read.st.n_countries || t >= read.st.n_countries || amount < 0 {
        return Err("invalid equipment transfer");
    }
    debug_assert_stock_rows(econ.equipment, s, t);
    let slot = kind.stock_slot().ok_or("non-land inventory transfer is not modelled")?;
    if s == t {
        return Ok(());
    }
    let space = i64::MAX - econ.equipment.stockpiles.get(t).and_then(|r| r.get(slot).copied()).unwrap_or(0);
    let (taken, lots) = draw_equipment_named_in(econ, s, slot, amount.min(space), false);
    if let Some(slot_t) = econ.equipment.stockpiles.get_mut(t).and_then(|r| r.get_mut(slot)) {
        *slot_t += taken;
    }
    if let Some(stock_t_map) = econ.equipment.named_inventory.stock.get_mut(t) {
        stock_t_map.merge(lots);
    }
    Ok(())
}

/// `send_equipment` of aircraft.
pub fn send_planes(
    w: &mut World,
    host: &dyn EconomyHost,
    source: u16,
    target: u16,
    kind: EquipmentType,
    amount: i64,
) -> Result<(), &'static str> {
    let (s, t) = (source as usize, target as usize);
    if s >= w.st.n_countries || t >= w.st.n_countries || amount < 0 {
        return Err("invalid plane transfer");
    }
    let p = plane_index(kind).ok_or("not an aircraft kind")?;
    if s == t {
        return Ok(());
    }
    let target_total = match p {
        0 => w.pools.fighters.get(t).copied().unwrap_or(0),
        1 => w.pools.cas.get(t).copied().unwrap_or(0),
        2 => w.pools.bombers.get(t).copied().unwrap_or(0),
        4 => w.pools.scouts.get(t).copied().unwrap_or(0),
        _ => w.pools.transports.get(t).copied().unwrap_or(0),
    };
    let space = i32::MAX as i64 - target_total.max(0) as i64;
    let (n, models) = draw_cargo_aircraft(w, CountryId(source), p, amount.min(space), &Default::default());
    let mut planes = [0i64; 5];
    if let Some(slot) = planes.get_mut(p) {
        *slot = n;
    }
    receive_cargo_aircraft(w, host, CountryId(target), &planes, &models);
    Ok(())
}

pub fn burn_fuel(w: &mut World, host: &dyn crate::EconomyProductionHost) {
    host.reconcile_unit_fuel_buffers(w);
}

pub fn division_upkeep(w: &mut World, host: &dyn EconomyHost) {
    let border = host.border_war_participant_ids(w);
    division_upkeep_with_border_skip(w, host, &border);
}

pub fn division_upkeep_with_border_skip(w: &mut World, host: &dyn EconomyHost, border: &BTreeSet<u32>) {
    let day = w.day;
    let dig_in: Vec<(u32, f32, f32)> = {
        let max = host.province_modifier_values(w, "max_dig_in_factor");
        let speed = host.province_modifier_values(w, "dig_in_speed_factor");
        let mut provinces: Vec<u32> = max.iter().chain(&speed).map(|x| x.0).collect();
        provinces.sort_unstable();
        provinces.dedup();
        let at = |list: &[(u32, f32)], p: u32| list.binary_search_by_key(&p, |x| x.0).ok().and_then(|k| list.get(k)).map_or(0.0, |x| x.1);
        provinces.into_iter().map(|p| (p, at(&max, p), at(&speed, p))).collect()
    };
    let mut army_group_marshal: HashMap<(u16, u32), Option<u32>> = HashMap::new();
    for g in &w.army_command.army_groups {
        for &army_id in &g.armies {
            army_group_marshal.entry((g.owner, army_id)).or_insert(g.marshal);
        }
    }
    let planning_skill: HashMap<(u16, u32), f32> = w
        .army_command
        .armies
        .iter()
        .map(|a| {
            let general = a
                .general
                .filter(|&g| aoww_world::inspection::army_leader_available(w, CountryId(a.owner), g))
                .and_then(|g| host.leader_stats(w, g))
                .map_or(0.0, |s| {
                    s[2] as f32 * aoww_types::cast::f64_to_f32(a.general.map_or(1.0, |g| host.unit_leader_skill_bonus_factor(w, g)))
                });
            let marshal = army_group_marshal
                .get(&(a.owner, a.id))
                .copied()
                .flatten()
                .filter(|&m| Some(m) != a.general && aoww_world::inspection::army_leader_available(w, CountryId(a.owner), m))
                .and_then(|m| {
                    let s = host.leader_stats(w, m)?;
                    Some(
                        s[2] as f32
                            * w.st.defines.field_marshal_army_bonus_ratio
                            * aoww_types::cast::f64_to_f32(host.unit_leader_skill_bonus_factor(w, m)),
                    )
                })
                .unwrap_or(0.0);
            ((a.owner, a.id), general + marshal)
        })
        .collect();
    let ability_hour = host.army_ability_hour(w);
    let hq_communications = host.army_hq_communications_snapshot(w, ability_hour);
    let hq_enabled = w.st.installed_dlcs.contains("Thunder at Our Gates");
    let mut intel_state_mods: HashMap<(u16, usize), [f32; 3]> = HashMap::new();
    if !w.intel.network_state.networks.is_empty() {
        let threshold = w.st.intel_data.network_rules.number("INTEL_NETWORK_STATE_MODIFIER_STRENGTH_THRESHOLD");
        let this = &*w;
        let mut active_states: Vec<usize> = this
            .intel
            .network_state
            .networks
            .iter()
            .filter(|n| !n.quiet)
            .flat_map(|n| {
                n.nodes.iter().filter_map(move |node| {
                    let s = node.state as usize;
                    (state_holder(this, s) == n.target
                        && host.intel_network_strength_in(this, CountryId(n.owner), n.target, node.state) >= threshold)
                        .then_some(s)
                })
            })
            .collect();
        if !active_states.is_empty() {
            active_states.sort_unstable();
            active_states.dedup();
            for d in &w.divisions {
                if let Some(state) = state_of_province(w, d.loc)
                    && active_states.binary_search(&state).is_ok()
                {
                    let actor = host.volunteer_belligerent(w, d);
                    intel_state_mods.entry((actor, state)).or_insert_with(|| {
                        [
                            aoww_types::cast::f64_to_f32(
                                host.intel_network_state_modifier_value(w, actor, state, "planning_speed").unwrap_or(0.0),
                            ),
                            aoww_types::cast::f64_to_f32(
                                host.intel_network_state_modifier_value(w, actor, state, "max_planning_factor").unwrap_or(0.0),
                            ),
                            aoww_types::cast::f64_to_f32(
                                host.intel_network_state_modifier_value(w, actor, state, "max_dig_in").unwrap_or(0.0),
                            ),
                        ]
                    });
                }
            }
        }
    }
    const PLANNING_MOD_KEYS: [&str; 4] = ["planning_speed", "max_planning", "max_planning_factor", "naval_invasion_planning_bonus_speed"];
    let mut assigned_army_mods: HashMap<(u16, u32), Vec<(u8, f32)>> = HashMap::new();
    for army in &w.army_command.armies {
        assigned_army_mods.entry((army.owner, army.id)).or_insert_with(|| {
            let mut entries = Vec::new();
            let mut push_commander = |ch: u32, marshal: bool| {
                let Some(character) = w.people.character_data.characters.get(ch as usize) else { return };
                if !aoww_world::inspection::army_leader_available(w, CountryId(army.owner), ch)
                    || marshal && !character.leader.as_ref().is_some_and(|l| l.is_field_marshal())
                {
                    return;
                }
                let traits: BTreeSet<_> = character
                    .leader
                    .as_ref()
                    .into_iter()
                    .flat_map(|l| l.traits.iter())
                    .chain(w.people.traits_added.get(&character.id).into_iter().flatten())
                    .filter(|name| host.unit_leader_has_trait(w, ch, name))
                    .collect();
                for name in traits {
                    if let Some(def) = w.st.border_war_traits.traits.get(name) {
                        for (key_idx, &key) in PLANNING_MOD_KEYS.iter().enumerate() {
                            let value = if marshal {
                                def.shared_modifiers.get(key).copied().unwrap_or(0.0) * w.st.defines.field_marshal_army_bonus_ratio as f64
                                    + def.marshal_modifiers.get(key).copied().unwrap_or(0.0)
                            } else {
                                def.modifiers.get(key).copied().unwrap_or(0.0)
                            };
                            entries.push((aoww_types::cast::to_u8(key_idx), aoww_types::cast::f64_to_f32(value)));
                        }
                    }
                }
            };
            if let Some(ch) = army.general {
                push_commander(ch, false);
            }
            if let Some(ch) = w
                .army_command
                .army_groups
                .iter()
                .find(|group| group.owner == army.owner && group.armies.contains(&army.id))
                .and_then(|group| group.marshal)
                && Some(ch) != army.general
            {
                push_commander(ch, true);
            }
            entries
        });
    }
    let deployed_hq_mods: HashMap<u32, [f32; 4]> = if !w.army_command.army_hq_deployments.is_empty() && hq_enabled {
        w.divisions
            .iter()
            .filter(|d| d.army != NONE)
            .filter_map(|d| {
                let mut m = CountryMods::default();
                host.add_deployed_hq_modifiers(w, &mut m, d, &PLANNING_MOD_KEYS, ability_hour);
                let vals = [m.planning_speed, m.max_planning, m.max_planning_factor, m.naval_invasion_planning_bonus_speed];
                (vals != [0.0; 4]).then_some((d.id, vals))
            })
            .collect()
    } else {
        HashMap::new()
    };
    let ability_begin = day as u64 * 24;
    let ability_end = ability_begin + 24;
    let ability_planning_speed: HashMap<u32, f32> =
        if w.army_command.army_ability_activations.iter().any(|r| r.started_hour < ability_end && r.expires_hour > ability_begin) {
            w.divisions
                .iter()
                .filter_map(|d| {
                    let v = host.army_ability_planning_speed_for_day(w, d, day);
                    (v != 0.0).then_some((d.id, v))
                })
                .collect()
        } else {
            HashMap::new()
        };
    let planned = host.advance_plan_planned_divisions(w);
    let invasion_planned: HashSet<u32> = w.naval.invasions.iter().flat_map(|p| p.divisions.iter().copied()).collect();
    let naval_target_bonus: HashMap<_, _> = w
        .divisions
        .iter()
        .filter(|d| invasion_planned.contains(&d.id))
        .map(|d| (d.id, host.naval_plan_target_planning_bonus(w, d)))
        .collect();
    let assigned: HashSet<u32> = w.army_command.battle_plans.iter().flat_map(|p| p.divisions.iter().copied()).collect();
    let engaged = host.battle_engaged_provinces(w);
    let named_combat = named_division_combat(w, host);
    let border_dig_in_map: Option<HashMap<u32, (f64, f64, f64)>> = (!w.war.conflicts.border_wars.is_empty()).then(|| {
        w.divisions
            .iter()
            .filter_map(|d| {
                let m = host.border_war_dig_in_modifiers(w, d.id);
                (m != (0.0, 0.0, 0.0)).then_some((d.id, m))
            })
            .collect()
    });
    let ability_upkeep = host.ability_values_by_division(
        w,
        &["dig_in_speed", "planning_decay_rate_factor", "dont_lose_dig_in_on_attack", "max_planning", "max_dig_in"],
        ability_hour,
    );
    let attacking: HashSet<u32> = w
        .divisions
        .iter()
        .filter(|d| {
            d.next != NO_HOP && w.controller.get(d.next as usize).is_some_and(|&c| w.wars.at_war(host.volunteer_belligerent(w, d), c.raw()))
        })
        .map(|d| d.id)
        .collect();
    let template_entrench: Vec<Vec<(u8, bool)>> =
        w.training_state.templates.iter().map(|ts| ts.iter().map(|t| (t.max_entrench(), t.engineer)).collect()).collect();
    let st = &*w.st;
    let country_mods = &w.countries.country_mods;
    let volunteer_deployments = &w.army_command.volunteer_deployments;
    let template_combat = &w.countries.template_combat;
    let human_country = w.session.human_country;
    w.divisions.par_iter_mut().for_each(|d| {
        if d.directive != TacticalDirective::None && day >= d.directive_until_day {
            d.directive = TacticalDirective::None;
        }
        let network = if intel_state_mods.is_empty() {
            [0.0; 3]
        } else {
            st.state_for_province
                .get(d.loc as usize)
                .copied()
                .filter(|s| !s.is_none())
                .and_then(|state| {
                    let actor = volunteer_deployments
                        .iter()
                        .find(|r| r.phase == 1 && r.sender == d.owner && r.ids.binary_search(&d.id).is_ok())
                        .map_or(d.owner.raw(), |r| r.receiver);
                    intel_state_mods.get(&(actor, state.index()))
                })
                .copied()
                .unwrap_or([0.0; 3])
        };
        let mut mods = country_mods.get(d.owner.index()).copied().unwrap_or_default();
        mods.planning_speed += network[0];
        mods.max_planning_factor += network[1];
        let rules = &st.defines.army_hq;
        let distance = hq_communications.get(&d.id).copied();
        let leader_factor = if hq_enabled {
            aoww_types::cast::f64_to_f32(rules.communications(&rules.leader_mod, distance, rules.no_hq_leader_mod))
        } else {
            1.0
        };
        let ability_factor = if hq_enabled {
            aoww_types::cast::f64_to_f32(rules.communications(&rules.ability, distance, rules.no_hq_ability))
        } else {
            1.0
        };
        if d.army != NONE
            && let Some(entries) = assigned_army_mods.get(&(d.owner.raw(), d.army as u32))
        {
            for &(key_idx, val) in entries {
                let scaled = val * leader_factor;
                match key_idx {
                    0 => mods.planning_speed += scaled,
                    1 => mods.max_planning += scaled,
                    2 => mods.max_planning_factor += scaled,
                    3 => mods.naval_invasion_planning_bonus_speed += scaled,
                    _ => {}
                }
            }
        }
        if !deployed_hq_mods.is_empty()
            && let Some(&vals) = deployed_hq_mods.get(&d.id)
        {
            mods.planning_speed += vals[0];
            mods.max_planning += vals[1];
            mods.max_planning_factor += vals[2];
            mods.naval_invasion_planning_bonus_speed += vals[3];
        }
        if !ability_planning_speed.is_empty() {
            mods.planning_speed += ability_planning_speed.get(&d.id).copied().unwrap_or(0.0) * ability_factor;
        }
        let df = &st.defines;
        let stationary = d.next == NO_HOP && d.progress_m == 0 && !engaged.contains(&d.loc);
        let naval_plan = invasion_planned.contains(&d.id);
        let ordered = d.strength > 0 && stationary && (d.front != NONE || planned.contains(&d.id) || naval_plan);
        let skill = planning_skill.get(&(d.owner.raw(), d.army as u32)).copied().unwrap_or(0.0);
        let combat = named_combat
            .get(&d.id)
            .copied()
            .or_else(|| template_combat.get(d.owner.index()).and_then(|ts| ts.get(d.template_id as usize)).copied().flatten());
        let comms = hq_communications.get(&d.id).copied();
        let hq = &df.army_hq;
        let comms_speed = if hq_enabled {
            aoww_types::cast::f64_to_f32(hq.communications(&hq.planning_speed, comms, hq.no_hq_planning_speed))
        } else {
            1.0
        };
        let comms_cap =
            if hq_enabled { aoww_types::cast::f64_to_f32(hq.communications(&hq.planning_cap, comms, hq.no_hq_planning_cap)) } else { 1.0 };
        let speed = (1.0 + skill * SKILL_PLANNING_SPEED_PER_CENT as f32 / 100.0 + mods.planning_speed).max(0.0)
            * (1.0 + combat.map_or(0.0, |c| c.initiative))
            * comms_speed;
        let gain = if naval_plan {
            naval_target_bonus.get(&d.id).copied().flatten().map_or(0, |extra| {
                aoww_types::cast::f32_to_i32(
                    (df.naval_invasion_planning_gain
                        * 1000.0
                        * speed
                        * (1.0 + mods.naval_invasion_planning_bonus_speed + aoww_types::cast::f64_to_f32(extra)).max(0.0)
                        * (1.0 - df.naval_invasion_planning_malus).max(0.0))
                    .round(),
                )
            })
        } else {
            aoww_types::cast::f32_to_i32((df.planning_gain * 1000.0 * speed).round())
        };
        let manual_move =
            human_country == Some(d.owner.raw()) && d.manual && d.front == NONE && d.order != NO_HOP && !assigned.contains(&d.id);
        let ability = ability_upkeep.get(&d.id).map_or([0.0; 5], |v| core::array::from_fn(|k| v.get(k).copied().unwrap_or(0.0)));
        let decay = if manual_move { df.player_order_planning_decay } else { df.planning_decay };
        let decay = if ability[1] != 0.0 { decay * (1.0 + ability[1]).max(0.0) } else { decay };
        let step = if ordered { gain } else { -aoww_types::cast::f32_to_i32((decay * 1000.0).round()) };
        let ceiling = aoww_types::cast::f32_to_i32(
            (((df.planning_max + mods.max_planning + ability[3]) * 1000.0 + skill * SKILL_MAX_PLANNING_PER_MILLE as f32)
                * (1.0 + mods.max_planning_factor).max(0.0)
                * comms_cap)
                .round(),
        );
        let ceiling = ceiling.clamp(0, i16::MAX as i32);
        if !border.contains(&d.id) {
            d.planning = aoww_types::cast::to_i16((i32::from(d.planning) + step).clamp(0, ceiling));
        }
        if d.strength > 0 && d.next == NO_HOP && d.progress_m == 0 {
            let (max_factor, speed) =
                dig_in.binary_search_by_key(&d.loc, |x| x.0).ok().and_then(|k| dig_in.get(k)).map_or((0.0, 0.0), |x| (x.1, x.2));
            let (extra_points, extra_max, extra_speed) =
                border_dig_in_map.as_ref().and_then(|m| m.get(&d.id).copied()).unwrap_or((0.0, 0.0, 0.0));
            let extra_points = extra_points + network[2] as f64 + ability[4] as f64;
            let per_day = 2.0 * (1.0 + speed as f64 + extra_speed).max(0.0) + ability[0].max(0.0) as f64;
            let gain = ((day as f64 + 1.0) * per_day).floor() - (day as f64 * per_day).floor();
            let (max_entrench, legacy_engineer) = template_entrench
                .get(d.owner.index())
                .and_then(|ts| ts.get(d.template_id as usize))
                .copied()
                .unwrap_or_else(|| (d.kind.max_entrench(), false));
            let max_entrench = combat.map_or(max_entrench, |c| {
                aoww_types::cast::f32_to_u8(
                    (max_entrench as f32 - if legacy_engineer { 5.0 } else { 0.0 } + c.entrenchment * df.dig_in_factor * 100.0)
                        .round()
                        .clamp(0.0, u8::MAX as f32),
                )
            });
            let max_entrench = if extra_points == 0.0 && extra_max == 0.0 {
                if max_factor == 0.0 {
                    max_entrench
                } else {
                    aoww_types::cast::f32_to_u8((max_entrench as f32 * (1.0 + max_factor)).round().clamp(0.0, u8::MAX as f32))
                }
            } else {
                let points = (max_entrench as f64 + extra_points * df.dig_in_factor as f64 * 100.0).round().clamp(0.0, u8::MAX as f64);
                aoww_types::cast::f64_to_u8((points * (1.0 + max_factor as f64 + extra_max).max(0.0)).round().clamp(0.0, u8::MAX as f64))
            };
            d.entrenchment = d.entrenchment.saturating_add(aoww_types::cast::f64_to_u8(gain.clamp(0.0, 255.0))).min(max_entrench);
        } else if !(ability[2] > 0.0 && attacking.contains(&d.id)) {
            d.entrenchment = 0;
        }
    });
}

pub fn draw_equipment(w: &mut World, c: usize, kind: usize, want: i64, allow_foreign: bool) -> i64 {
    let (mut econ, _) = crate::world_view::split(w);
    draw_equipment_in(&mut econ, c, kind, want, allow_foreign)
}

pub fn draw_equipment_in(econ: &mut crate::world_view::EconomyMut<'_>, c: usize, kind: usize, want: i64, allow_foreign: bool) -> i64 {
    draw_equipment_named_in(econ, c, kind, want, allow_foreign).0
}
