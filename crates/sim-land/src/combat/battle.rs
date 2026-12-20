use super::{
    AbilityMarch, CombatExtras, ControllerPenalty, controller_penalty, edge_length, forced_retreat_required, next_hop, next_hop_passage,
    next_hop_passage_rail, next_hop_rail, passage_allows, regional_air_speed_multiplier,
};
use crate::railway_guns::RAILWAY_GUN_SETUP_HOURS;
use aoww_types::rng::{self, Stream};
use aoww_types::{CountryId, WeatherCondition};
use aoww_world::state::division_template::{DivProfile, DivisionTemplate, TemplateCombat};
use aoww_world::state::paradrop::ParaDrop;
use aoww_world::types::{Division, DivisionKind, NO_SLOT, TacticalDirective};
use aoww_world::wars::Wars;
use aoww_world::{FULL, NO_HOP, RAIL_LAND, Static, World, template_of};

const RAIL_SPEEDUP: i32 = 6;

/// Engine rule (docs/land.md#fort-damage): each attacked hour may knock
/// out a fort level with `LAND_COMBAT_FORT_DAMAGE_CHANCE` times the
/// attackers' multiplier; a province loses at most one level a day.
pub fn settle_combat_fort_damage(w: &mut World, siege: &std::collections::BTreeMap<u32, (u32, f32)>) {
    let chance = w.st.defines.land_combat_fort_damage_chance as f64 / 100.0;
    if chance <= 0.0 {
        return;
    }
    for (&p, &(hours, factor)) in siege {
        let i = p as usize;
        if w.buildings.land_forts.get(i).is_none_or(|&f| f == 0) {
            continue;
        }
        let hourly = (chance * factor as f64).clamp(0.0, 1.0);
        let daily = 1.0 - (1.0 - hourly).powi(aoww_types::cast::to_i32(hours));
        if rng::unit(Stream::LandBattle, &[u64::from(w.day), p as u64]) < daily
            && let Some(fort) = w.buildings.land_forts.get_mut(i)
        {
            *fort -= 1;
            if let Some(dmg) = w.buildings.land_fort_damage.get_mut(i) {
                *dmg = dmg.saturating_add(1).min(10);
            }
        }
    }
}

/// The read-only world state one hour of land movement reads.
#[derive(Clone, Copy)]
pub struct MoveInputs<'a> {
    pub st: &'a Static,
    pub infra: &'a [i32],
    pub controller: &'a [CountryId],
    pub supply: &'a [i32],
    pub incoming: &'a [i32],
    pub supply_ratio: &'a [u16],
    pub field: &'a [u16],
    pub orders: &'a [Vec<u16>],
    pub rail: &'a [u8],
    pub wars: &'a Wars,
    pub weather: &'a [WeatherCondition],
    pub templates: &'a [Vec<DivisionTemplate>],
    pub passage: &'a [bool],
    pub province_speed: &'a [(u32, f32)],
    pub paradrops: &'a [ParaDrop],
    pub zone_air_superiority: &'a [Option<(u16, u16)>],
    pub penalties: &'a [ControllerPenalty],
}

/// One division's own inputs for this hour.
#[derive(Clone, Copy, Default)]
pub struct MoveUnit {
    pub dmg: (i32, i32),
    pub in_battle: bool,
    /// Actual front participation, independent of rounded or zero damage.
    pub climate_in_battle: bool,
    pub tc: Option<TemplateCombat>,
    pub hour: u32,
    pub fuel_ratio: u16,
    pub belligerent: u16,
    pub hq_speed: f32,
    pub ability: AbilityMarch,
    /// `army_morale_factor` and `army_org_regain` of the division's country: more (or less)
    /// organisation regained each hour.
    pub org_regain_factor: f32,
    pub marine_grace: u16,
    /// `special_forces_no_supply_grace`: extra grace hours of special forces.
    pub special_forces_grace: u16,
    /// `winter_attrition_factor` of the country of the division.
    pub winter_attrition_factor: f32,
    /// `org_loss_at_low_org_factor` of the country of the division.
    pub low_org_loss_factor: f32,
    /// `army_strength_factor` of the country of the division.
    pub strength_factor: f32,
    /// `army_armor_speed_factor` of the country of the division.
    pub armor_speed_factor: f32,
    /// `army_org` of the country of the division.
    pub org_flat: f32,
    /// `army_retreat_speed_factor` of the country of the division.
    pub retreat_speed_factor: f32,
}

/// One hour of a division's movement, supply, organisation and attrition.
pub fn move_division(v: &MoveInputs<'_>, d: &mut Division, u: MoveUnit) {
    let MoveInputs {
        st,
        infra,
        controller,
        supply,
        incoming,
        supply_ratio,
        field,
        orders,
        rail,
        wars,
        weather,
        templates,
        passage,
        province_speed,
        paradrops,
        zone_air_superiority,
        penalties,
    } = *v;
    let MoveUnit {
        dmg,
        in_battle,
        climate_in_battle,
        tc,
        hour,
        fuel_ratio,
        belligerent,
        hq_speed,
        ability,
        org_regain_factor,
        marine_grace,
        special_forces_grace,
        winter_attrition_factor,
        low_org_loss_factor,
        strength_factor,
        armor_speed_factor,
        org_flat,
        retreat_speed_factor,
    } = u;
    if d.strength <= 0 {
        return;
    }
    let loc = d.loc as usize;
    let climate_weather = weather.get(loc).copied().unwrap_or(WeatherCondition::Clear);
    crate::acclimatization::tick(st, template_of(templates, d), d, climate_weather, in_battle || climate_in_battle);
    let drop = paradrops.binary_search_by_key(&d.id, |p| p.division).ok().and_then(|k| paradrops.get(k));
    if forced_retreat_required(st, controller, wars, passage, paradrops, d, belligerent) {
        let mut options: Vec<u32> =
            st.map.neighbors(loc).iter().copied().filter(|&q| controller.get(q as usize).is_some_and(|&c| c == belligerent)).collect();
        options.sort_by_key(|&q| (std::cmp::Reverse(supply.get(q as usize).copied().unwrap_or(0)), q));
        let retreat = options.get(d.id as usize % options.len().clamp(1, 3)).copied();
        let breakout = || {
            let hop2 = st
                .map
                .neighbors(loc)
                .iter()
                .flat_map(|&q| st.map.neighbors(q as usize).iter().copied())
                .filter(|&r| {
                    controller.get(r as usize).is_some_and(|&c| c == belligerent) && st.land.get(r as usize).copied().unwrap_or(false)
                })
                .max_by_key(|&r| (supply.get(r as usize).copied().unwrap_or(0), std::cmp::Reverse(r)));
            if hop2.is_some() || d.kind != DivisionKind::Armor || fuel_ratio == 0 {
                return hop2;
            }
            st.map
                .neighbors(loc)
                .iter()
                .flat_map(|&q| st.map.neighbors(q as usize).iter().copied())
                .flat_map(|r| st.map.neighbors(r as usize).iter().copied())
                .filter(|&s| {
                    controller.get(s as usize).is_some_and(|&c| c == belligerent) && st.land.get(s as usize).copied().unwrap_or(false)
                })
                .max_by_key(|&s| (supply.get(s as usize).copied().unwrap_or(0), std::cmp::Reverse(s)))
        };
        match retreat {
            Some(q) => {
                if d.directive == TacticalDirective::LastStand {
                    d.strength = 0;
                } else {
                    d.loc = q;
                    let lost = (0.5 / (1.0 + retreat_speed_factor).max(0.1)).clamp(0.0, 1.0);
                    d.org = aoww_types::cast::f32_to_i32(((d.org as f32) * (1.0 - lost)).round());
                    d.next = NO_HOP;
                    d.progress_m = 0;
                    d.entrenchment = 0;
                }
            }
            None => match breakout() {
                Some(r) => {
                    d.loc = r;
                    d.org = 0;
                    if d.kind == DivisionKind::Armor {
                        d.strength = d.strength * 70 / 100;
                    } else {
                        d.strength /= 2;
                    }
                    d.next = NO_HOP;
                    d.progress_m = 0;
                    d.entrenchment = 0;
                }
                None => d.strength = 0,
            },
        }
        return;
    }
    let (org_dmg, str_dmg) = dmg;
    let target = 1000 - supply_ratio.get(loc).copied().unwrap_or(1000).min(1000) as i32;
    let rate = aoww_types::cast::f32_to_i32((st.defines.army_max_supply_ratio_gain_per_hour * 1000.0).round().max(1.0));
    if drop.is_some_and(|p| p.supply_grace_active_at_hour(hour)) || (hour as u64) < ability.supplied_until_hour {
        d.supply_lack = 0;
    } else if target > 0 {
        if d.supply_grace_left > 0 {
            d.supply_grace_left = d.supply_grace_left.saturating_sub(1);
        } else {
            let lack = d.supply_lack as i32;
            d.supply_lack = aoww_types::cast::to_u16(lack + (target - lack).clamp(-rate, rate));
        }
    } else {
        let lack = d.supply_lack as i32;
        d.supply_lack = aoww_types::cast::to_u16(lack + (target - lack).clamp(-rate, rate));
        let max_grace = st.defines.supply_grace
            + if tc.is_some_and(|c| c.is_marine) { marine_grace } else { 0 }
            + if tc.is_some_and(|c| c.is_special_forces) { special_forces_grace } else { 0 };
        if d.supply_lack == 0 && d.supply_grace_left < max_grace {
            d.supply_grace_left = (d.supply_grace_left + 1).min(max_grace);
        }
    }
    let supplied = 1000 - d.supply_lack as i32;
    let (full, none) = (st.defines.org_regain_supplied, st.defines.org_regain_unsupplied);
    let morale = 1.0 + st.defines.out_of_supply_morale * (1000 - supplied) as f32 / 1000.0;
    let mut regen = aoww_types::cast::f32_to_i32((none + (full - none) * supplied / 1000) as f32 * morale);
    let unreliable = tc.map_or(0.0, |c| 1.0 - c.reliability.clamp(0.0, 1.0));
    if let Some(tc) = tc {
        regen = aoww_types::cast::f32_to_i32((regen as f32 * tc.morale / 0.3).round());
        regen = aoww_types::cast::f32_to_i32((regen as f32 * (1.0 + st.defines.reliability_org_regain * unreliable).max(0.0)).round());
    }
    let cur_weather = weather.get(loc).copied().unwrap_or(WeatherCondition::Clear);
    regen = crate::acclimatization::recover_org(regen, d, cur_weather, &st.defines, ability.heat_attrition);
    regen = aoww_types::cast::f32_to_i32((regen as f32 * (1.0 + org_regain_factor).max(0.0)).round());

    if in_battle {
        regen = 0;
        if !d.manual && d.next != NO_HOP && controller.get(d.next as usize).is_some_and(|&c| c == belligerent) {
            d.next = NO_HOP;
            d.progress_m = 0;
        }
    }
    if let Some(drop) = drop {
        regen = aoww_types::cast::f32_to_i32((regen as f32 * drop.regain_multiplier(hour, &st.defines)).round());
    }
    let org_dmg =
        if org_flat != 0.0 { aoww_types::cast::f32_to_i32(((org_dmg as f32) / (1.0 + org_flat / 60.0).max(0.1)).round()) } else { org_dmg };
    let org_dmg = if d.org < FULL / 5 && low_org_loss_factor != 0.0 {
        aoww_types::cast::f32_to_i32(((org_dmg as f32) * (1.0 + low_org_loss_factor).max(0.0)).round())
    } else {
        org_dmg
    };
    d.org = (d.org - org_dmg + regen).clamp(0, FULL);
    let str_dmg = if strength_factor != 0.0 {
        aoww_types::cast::f32_to_i32(((str_dmg as f32) / (1.0 + strength_factor).max(0.1)).round())
    } else {
        str_dmg
    };
    d.strength = (d.strength - str_dmg).max(0);
    let supplied_f = supplied as f32 / 1000.0;
    let threshold = st.defines.supply_threshold_for_army_attrition;
    if supplied_f < threshold {
        let attrition = st.defines.out_of_supply_attrition * (1.0 - supplied_f / threshold);
        let scale = tc.map_or(1.0, |c| 1.0 - c.reliability.clamp(0.0, 1.0));
        let millionths = aoww_types::cast::f64_to_u64(
            (FULL as f64 * attrition as f64 * st.defines.attrition_equipment_loss_chance as f64 * scale as f64 * 1_000_000.0)
                .round()
                .max(0.0),
        );
        let accumulated = millionths.saturating_add(d.supply_attrition_carry as u64);
        let loss = aoww_types::cast::to_i32((accumulated / 1_000_000).min(i32::MAX as u64));
        d.supply_attrition_carry = aoww_types::cast::to_u32(accumulated % 1_000_000);
        d.strength = (d.strength - loss).max(0);
    }
    {
        let scale = tc.map_or(1.0, |c| 1.0 - c.reliability.clamp(0.0, 1.0));
        let millionths = crate::acclimatization::winter_attrition_millionths(
            climate_weather,
            wars.any(belligerent),
            d.acclimatization[0],
            scale,
            winter_attrition_factor,
            st.defines.attrition_equipment_loss_chance,
            st.defines.winter_attrition_level,
        );
        if millionths > 0 {
            let accumulated = millionths.saturating_add(u64::from(d.supply_attrition_carry));
            d.strength = (d.strength - aoww_types::cast::to_i32((accumulated / 1_000_000).min(i32::MAX as u64))).max(0);
            d.supply_attrition_carry = aoww_types::cast::to_u32(accumulated % 1_000_000);
        }
    }
    let org_cap =
        aoww_types::cast::f32_to_i32(FULL as f32 * (st.defines.supply_org_max_cap + (1.0 - st.defines.supply_org_max_cap) * supplied_f));
    d.org = d.org.min(org_cap);
    if d.next != NO_HOP {
        let next = d.next;
        let next_ctrl = controller.get(next as usize).map(|c| c.raw());
        if !(ability.keep_dig_in
            && !next_ctrl.is_some_and(|c| passage_allows(passage, st.n_countries, CountryId(belligerent), CountryId(c))))
        {
            d.entrenchment = 0;
        }
        if !next_ctrl.is_some_and(|c| passage_allows(passage, st.n_countries, CountryId(belligerent), CountryId(c))) {
            if !next_ctrl.is_some_and(|c| wars.at_war(belligerent, c)) {
                d.next = NO_HOP;
                d.progress_m = 0;
            }
        } else if d.org > FULL / 4 {
            let inc_loc = incoming.get(loc).copied().unwrap_or(0);
            let rail_intact = rail.get(loc).copied() == Some(RAIL_LAND)
                && rail.get(next as usize).copied() == Some(RAIL_LAND)
                && inc_loc == 0
                && ![aoww_types::cast::to_u32(loc), next]
                    .iter()
                    .any(|&p| controller_penalty(penalties, p, d.owner.raw()).is_some_and(|c| c.no_rail));
            let by_rail = rail_intact
                && !st.map.neighbors(loc).iter().any(|&q| controller.get(q as usize).is_some_and(|c| wars.at_war(belligerent, c.raw())));
            let gun_by_rail = d.kind == DivisionKind::RailwayGun && rail_intact;
            let speed = if d.kind == DivisionKind::RailwayGun {
                if gun_by_rail { 4000 * RAIL_SPEEDUP } else { 0 }
            } else if by_rail {
                4000 * RAIL_SPEEDUP
            } else {
                let infra_loc = infra.get(loc).copied().unwrap_or(0);
                let terrain_next = st.terrain_speed.get(next as usize).copied().unwrap_or(100);
                let mut s = d.kind.base_speed_m_h() * (80 + 5 * infra_loc) / 100 * terrain_next / 100;
                let recon_mult = template_of(templates, d).map_or(1.0, |t| t.speed_mult());
                s = aoww_types::cast::f32_to_i32((s as f32 * recon_mult * tc.map_or(1.0, |c| c.speed_factor)).round());
                if let Some(c) = tc
                    && let Some(&terrain) = st.prov_terrain.get(next as usize)
                    && let Some(&modifier) = c.terrain_movement.get(terrain as usize)
                {
                    s = aoww_types::cast::f64_to_i32((s as f64 * (1.0 + modifier as f64)).round());
                }
                if matches!(d.kind, DivisionKind::Armor | DivisionKind::Cavalry) && armor_speed_factor != 0.0 {
                    s = aoww_types::cast::f64_to_i32((s as f64 * (1.0 + armor_speed_factor as f64).max(0.0)).round());
                }
                if matches!(d.kind, DivisionKind::Armor | DivisionKind::Motorized) {
                    let minimum = st.defines.supply_routing.army_out_of_fuel_speed_mult as f64;
                    s = aoww_types::cast::f64_to_i32(
                        (s as f64 * (minimum + (1.0 - minimum) * fuel_ratio.min(1000) as f64 / 1000.0)).round(),
                    );
                    if tc.is_none() && d.kind == DivisionKind::Armor && fuel_ratio > 0 && terrain_next <= 75 {
                        s = s * 60 / 100;
                    }
                }
                if inc_loc > 0 {
                    if inc_loc >= 80 {
                        s = 0;
                    } else {
                        s = s * 25 / 100;
                    }
                }
                let air_speed =
                    regional_air_speed_multiplier(st, zone_air_superiority, wars, loc, belligerent, tc.map_or(0.0, |c| c.anti_air_attack));
                s = aoww_types::cast::f32_to_i32((s as f32 * air_speed).round());
                let target_weather = match (weather.get(loc).copied(), weather.get(next as usize).copied()) {
                    (Some(WeatherCondition::Mud), _) | (_, Some(WeatherCondition::Mud)) => WeatherCondition::Mud,
                    (Some(WeatherCondition::DeepSnow), _) | (_, Some(WeatherCondition::DeepSnow)) => WeatherCondition::DeepSnow,
                    (Some(WeatherCondition::MonsoonRain), _) | (_, Some(WeatherCondition::MonsoonRain)) => WeatherCondition::MonsoonRain,
                    _ => WeatherCondition::Clear,
                };
                let w_speed = match target_weather {
                    WeatherCondition::Mud => 50,
                    WeatherCondition::DeepSnow => 65,
                    WeatherCondition::MonsoonRain => 75,
                    _ => 100,
                };
                if target_weather == WeatherCondition::DeepSnow {
                    let baseline = s * w_speed / 100;
                    s = baseline + aoww_types::cast::f32_to_i32(((s - baseline).max(0) as f32 * d.acclimatization[0]).round());
                } else {
                    s = s * w_speed / 100;
                }
                if let Ok(i) = province_speed.binary_search_by_key(&next, |x| x.0)
                    && let Some(&(_, spd)) = province_speed.get(i)
                {
                    s = aoww_types::cast::f64_to_i32((s as f64 * (1.0 + spd as f64).max(0.0)).round());
                }
                if let Some(c) = controller_penalty(penalties, next, d.owner.raw())
                    && c.speed != 0.0
                {
                    s = aoww_types::cast::f64_to_i32((s as f64 * (1.0 + c.speed as f64).max(0.0)).round());
                }
                if let Some(class) = st.defines.river_class(st.map.river_index(aoww_types::cast::to_u32(loc), next)) {
                    let bonus = tc.map_or(0.0, |c| c.special.river_movement);
                    let river_spd = st.defines.river_speed.get(class).copied().unwrap_or(0.0);
                    s = aoww_types::cast::f64_to_i32((s as f64 * (1.0 + river_spd as f64 + bonus as f64).max(0.0)).round());
                }
                if hq_speed.is_finite() && hq_speed != 0.0 {
                    s = aoww_types::cast::f64_to_i32((s as f64 * (1.0 + hq_speed as f64).max(0.0)).round().clamp(0.0, i32::MAX as f64));
                }
                s
            };
            d.progress_m = d.progress_m.saturating_add(speed);
            if speed > 0 && !by_rail && !gun_by_rail {
                let max_org = tc.map_or_else(|| DivProfile::fallback(d.kind).org, |c| c.profile.org).max(1.0);
                let points = -st.defines.hourly_org_movement_impact * (1.0 - st.defines.reliability_org_moving * unreliable);
                let points =
                    if ability.org_loss_when_moving != 0.0 { points * (1.0 + ability.org_loss_when_moving).max(0.0) } else { points };
                let loss = aoww_types::cast::f32_to_i32((points / max_org * FULL as f32).round());
                d.org = (d.org - loss).max(0);
            }
            let w_march = match (weather.get(loc).copied(), weather.get(next as usize).copied()) {
                (Some(WeatherCondition::DeepSnow), _) | (_, Some(WeatherCondition::DeepSnow)) => WeatherCondition::DeepSnow,
                (Some(WeatherCondition::Mud), _) | (_, Some(WeatherCondition::Mud)) => WeatherCondition::Mud,
                (Some(WeatherCondition::MonsoonRain), _) | (_, Some(WeatherCondition::MonsoonRain)) => WeatherCondition::MonsoonRain,
                _ => WeatherCondition::Clear,
            };
            let march_attrition = match w_march {
                WeatherCondition::DeepSnow => st.defines.march_attrition_deep_snow,
                WeatherCondition::Mud => st.defines.march_attrition_mud,
                WeatherCondition::MonsoonRain => st.defines.march_attrition_monsoon,
                _ => 0,
            };
            if d.progress_m >= edge_length(st, d.loc, next) {
                if march_attrition > 0 && !by_rail && !gun_by_rail {
                    let climate_remaining = if w_march == WeatherCondition::DeepSnow { 1.0 - d.acclimatization[0] } else { 1.0 };
                    let toll = aoww_types::cast::f32_to_i32(
                        (march_attrition as f32 * climate_remaining * (1.0 + st.defines.reliability_weather * unreliable)).round(),
                    );
                    d.strength = (d.strength - toll).max(0);
                }
                d.loc = next;
                if d.kind == DivisionKind::RailwayGun {
                    d.rail_ready_hour = hour.saturating_add(RAILWAY_GUN_SETUP_HOURS);
                }
                let is_gun = d.kind == DivisionKind::RailwayGun;
                d.next = match (d.manual, d.order_slot) {
                    (false, _) if is_gun => next_hop_rail(st, field, controller, rail, next, CountryId(belligerent)),
                    (false, _) => next_hop(st, field, controller, next, CountryId(belligerent)),
                    (true, NO_SLOT) => NO_HOP,
                    (true, slot) if is_gun => orders
                        .get(slot as usize)
                        .map_or(NO_HOP, |ord| next_hop_passage_rail(st, ord, controller, rail, next, CountryId(belligerent), passage)),
                    (true, slot) => orders
                        .get(slot as usize)
                        .map_or(NO_HOP, |ord| next_hop_passage(st, ord, controller, next, CountryId(belligerent), passage)),
                };
                d.progress_m = 0;
                d.entrenchment = 0;
            }
        }
    }
}

impl CombatExtras<'_> {
    pub fn state_fort_factor(&self, province: u32, coastal: bool) -> f32 {
        let value = self
            .fort_effectiveness
            .binary_search_by_key(&province, |r| r.0)
            .ok()
            .and_then(|i| self.fort_effectiveness.get(i))
            .map_or(0.0, |r| if coastal { r.2 } else { r.1 });
        (1.0 + value).max(0.0)
    }
}
